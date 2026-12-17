//! Request handling for the Workers runtime.

use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use wasm_bindgen::{JsCast, JsValue};
use worker::{
    Context, D1Database, Date, Env, FormEntry, Method, Request, Response, console_error,
    console_log, event,
};

use crate::ai::{self, ChatLine, Prompt};
use crate::irc::Report;
use crate::networks::{self, NetworkSpec};
use crate::{MAX_BODY_BYTES, admin, auth, preview, store, valid_language};

/// An error answered to the client as `{"error": "…"}`.
struct ApiError {
    status: u16,
    message: String,
}

impl ApiError {
    fn new(status: u16, message: &str) -> Self {
        Self {
            status,
            message: message.to_string(),
        }
    }
}

impl From<worker::Error> for ApiError {
    fn from(err: worker::Error) -> Self {
        console_error!(
            "{}",
            json!({"event": "internal_error", "error": err.to_string()})
        );
        Self::new(500, "Something went wrong. Please try again.")
    }
}

impl From<worker::KvError> for ApiError {
    fn from(err: worker::KvError) -> Self {
        Self::from(worker::Error::from(err))
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn now_seconds() -> i64 {
    (Date::now().as_millis() / 1000) as i64
}

fn now_millis() -> u64 {
    Date::now().as_millis()
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, ctx: Context) -> worker::Result<Response> {
    let specs = networks::from_env(&env);
    let host = req
        .url()?
        .host_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if let Some(spec) = networks::for_host(&specs, &host) {
        return private_host(req, &env, spec).await;
    }
    let path = req.path();
    if path == "/irc" {
        // The network answers with a WebSocket, passed through untouched.
        return irc_connect(req, &env, network_stub(&env)?).await;
    }
    let method = req.method();
    let result = if path == "/admin" || path.starts_with("/admin/") {
        admin_route(req, &env, method, &path, &specs).await
    } else {
        api_route(req, &env, &ctx, method, &path).await
    };
    let mut response = match result {
        Ok(response) => response,
        Err(err) => Response::from_json(&json!({"error": err.message}))?.with_status(err.status),
    };
    let headers = response.headers_mut();
    headers.set("X-Content-Type-Options", "nosniff")?;
    headers.set("Referrer-Policy", "no-referrer")?;
    headers.set("Cache-Control", "no-store")?;
    Ok(response)
}

/// Where the network lives: one object for everyone, near its first users.
fn network_stub(env: &Env) -> worker::Result<worker::Stub> {
    env.durable_object("IRC")?
        .get_by_name_with_location_hint("network", "weur")
}

/// Where a private network lives: its own object, near the public one.
fn private_stub(env: &Env, spec: &NetworkSpec) -> worker::Result<worker::Stub> {
    env.durable_object("IRC")?
        .get_by_name_with_location_hint(&spec.object_name(), "weur")
}

/// A private network's own domain serves only its IRC address and a page
/// for browsers that says how to connect.
async fn private_host(req: Request, env: &Env, spec: &NetworkSpec) -> worker::Result<Response> {
    let upgrade = req.headers().get("Upgrade")?.unwrap_or_default();
    if upgrade.eq_ignore_ascii_case("websocket") {
        return irc_connect(req, env, private_stub(env, spec)?).await;
    }
    let mut response = match (req.method(), req.path().as_str()) {
        (Method::Get | Method::Head, "/") => {
            let mut page = Response::from_html(networks::landing_page(spec))?;
            let headers = page.headers_mut();
            headers.set(
                "Content-Security-Policy",
                "default-src 'none'; style-src 'unsafe-inline'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'",
            )?;
            headers.set("Cache-Control", "public, max-age=300")?;
            page
        }
        (Method::Get | Method::Head, "/robots.txt") => {
            Response::ok("User-agent: *\nDisallow: /\n")?
        }
        _ => Response::error("Not found", 404)?,
    };
    let headers = response.headers_mut();
    headers.set("X-Content-Type-Options", "nosniff")?;
    headers.set("Referrer-Policy", "no-referrer")?;
    headers.set("X-Robots-Tag", "noindex")?;
    if headers.get("Cache-Control")?.is_none() {
        headers.set("Cache-Control", "no-store")?;
    }
    Ok(response)
}

/// Hands an IRC client's WebSocket to a network.
async fn irc_connect(req: Request, env: &Env, stub: worker::Stub) -> worker::Result<Response> {
    let upgrade = req.headers().get("Upgrade")?.unwrap_or_default();
    if !upgrade.eq_ignore_ascii_case("websocket") {
        return Response::error(
            "This address is for IRC clients that connect over WebSocket.",
            426,
        );
    }
    let address = req.headers().get("CF-Connecting-IP")?.unwrap_or_default();
    let outcome = env
        .rate_limiter("IRC_CONNECT_LIMIT")?
        .limit(address)
        .await?;
    if !outcome.success {
        return Response::error("Too many connections. Wait a minute and try again.", 429);
    }
    stub.fetch_with_request(req).await
}

/// A network's numbers for the dashboard, if it answers.
async fn network_report(stub: worker::Result<worker::Stub>) -> Option<Report> {
    let mut response = stub
        .ok()?
        .fetch_with_str("https://network/report")
        .await
        .ok()?;
    response.json().await.ok()
}

/// Asks a network to change something; returns its status and answer.
async fn network_call(
    stub: &worker::Stub,
    path: &str,
    body: Value,
) -> worker::Result<(u16, Value)> {
    let mut init = worker::RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(JsValue::from_str(&body.to_string())));
    let request = Request::new_with_init(&format!("https://network{path}"), &init)?;
    let mut response = stub.fetch_with_request(request).await?;
    let status = response.status_code();
    let answer = response.json::<Value>().await.unwrap_or(Value::Null);
    Ok((status, answer))
}

fn form_field(form: &worker::FormData, name: &str) -> String {
    match form.get(name) {
        Some(FormEntry::Field(value)) => value.trim().to_string(),
        _ => String::new(),
    }
}

async fn api_route(
    req: Request,
    env: &Env,
    ctx: &Context,
    method: Method,
    path: &str,
) -> ApiResult<Response> {
    match (method, path) {
        (Method::Get, "/" | "/v1/health") => Ok(Response::from_json(
            &json!({"ok": true, "version": crate::VERSION}),
        )?),
        (Method::Get, "/v1/me") => {
            let device = authenticate(&req, env, ctx).await?;
            Ok(Response::from_json(&json!({"device": device.name}))?)
        }
        (Method::Post, "/v1/summarize") => ai_feature(req, env, ctx, "summarize").await,
        (Method::Post, "/v1/translate") => ai_feature(req, env, ctx, "translate").await,
        (Method::Post, "/v1/ask") => ai_feature(req, env, ctx, "ask").await,
        (Method::Get, "/v1/preview") => link_preview(req, env, ctx).await,
        _ => Err(ApiError::new(404, "Not found")),
    }
}

async fn authenticate(req: &Request, env: &Env, ctx: &Context) -> ApiResult<store::Device> {
    let header = req.headers().get("Authorization")?;
    let token = auth::bearer(header.as_deref()).ok_or_else(|| {
        ApiError::new(
            401,
            "A device token is required. Add one in Chat App's preferences.",
        )
    })?;
    let db = env.d1("DB")?;
    let device = store::device_for_token(&db, &auth::sha256_hex(token))
        .await?
        .ok_or_else(|| ApiError::new(401, "This device token is not valid or was revoked."))?;
    let (id, now) = (device.id, now_seconds());
    ctx.wait_until(async move {
        if let Err(err) = store::touch_device(&db, id, now).await {
            console_error!(
                "{}",
                json!({"event": "touch_failed", "error": err.to_string()})
            );
        }
    });
    Ok(device)
}

async fn check_rate(env: &Env, binding: &str, device: &store::Device) -> ApiResult<()> {
    let outcome = env
        .rate_limiter(binding)?
        .limit(device.id.to_string())
        .await?;
    if outcome.success {
        Ok(())
    } else {
        Err(ApiError::new(
            429,
            "Too many requests. Wait a minute and try again.",
        ))
    }
}

/// Reads at most `MAX_BODY_BYTES` of the body.
async fn read_body(req: &mut Request) -> ApiResult<Vec<u8>> {
    let too_large = || ApiError::new(413, "The request is too large.");
    let declared = req
        .headers()
        .get("Content-Length")?
        .and_then(|value| value.parse::<usize>().ok());
    if declared.is_some_and(|length| length > MAX_BODY_BYTES) {
        return Err(too_large());
    }
    let mut body = Vec::new();
    let mut stream = req.stream()?;
    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk?);
        if body.len() > MAX_BODY_BYTES {
            return Err(too_large());
        }
    }
    Ok(body)
}

fn parse<T: for<'de> Deserialize<'de>>(body: &[u8]) -> ApiResult<T> {
    serde_json::from_slice(body).map_err(|_| ApiError::new(400, "The request is not valid."))
}

#[derive(Deserialize)]
struct SummarizeRequest {
    #[serde(default)]
    conversation: String,
    lines: Vec<ChatLine>,
    #[serde(default)]
    nick: String,
    #[serde(default)]
    language: String,
}

#[derive(Deserialize)]
struct TranslateRequest {
    text: String,
    #[serde(default)]
    target: String,
}

#[derive(Deserialize)]
struct AskRequest {
    question: String,
    #[serde(default)]
    conversation: String,
    #[serde(default)]
    lines: Vec<ChatLine>,
    #[serde(default)]
    nick: String,
}

fn check_short(value: &str, max: usize) -> ApiResult<()> {
    if value.chars().count() > max {
        Err(ApiError::new(400, "A field of the request is too long."))
    } else {
        Ok(())
    }
}

fn check_language(value: &str) -> ApiResult<()> {
    if valid_language(value) {
        Ok(())
    } else {
        Err(ApiError::new(
            400,
            "Name the language in words, like \"English\".",
        ))
    }
}

/// Builds the prompt for a feature, and the name of the answer field.
fn prompt_for(feature: &str, body: &[u8]) -> ApiResult<(Prompt, &'static str)> {
    match feature {
        "summarize" => {
            let request: SummarizeRequest = parse(body)?;
            if request.lines.is_empty() {
                return Err(ApiError::new(400, "There are no messages to summarize."));
            }
            check_short(&request.conversation, 100)?;
            check_short(&request.nick, 64)?;
            check_language(&request.language)?;
            Ok((
                ai::summary_prompt(
                    &request.conversation,
                    &request.lines,
                    &request.nick,
                    &request.language,
                ),
                "summary",
            ))
        }
        "translate" => {
            let request: TranslateRequest = parse(body)?;
            if request.text.trim().is_empty() {
                return Err(ApiError::new(400, "There is no text to translate."));
            }
            check_short(&request.text, 4000)?;
            check_language(&request.target)?;
            Ok((
                ai::translate_prompt(&request.text, &request.target),
                "translation",
            ))
        }
        _ => {
            let request: AskRequest = parse(body)?;
            if request.question.trim().is_empty() {
                return Err(ApiError::new(400, "Ask a question."));
            }
            check_short(&request.question, 2000)?;
            check_short(&request.conversation, 100)?;
            check_short(&request.nick, 64)?;
            Ok((
                ai::ask_prompt(
                    &request.question,
                    &request.conversation,
                    &request.lines,
                    &request.nick,
                ),
                "answer",
            ))
        }
    }
}

async fn ai_feature(
    mut req: Request,
    env: &Env,
    ctx: &Context,
    feature: &'static str,
) -> ApiResult<Response> {
    let started = now_millis();
    let device = authenticate(&req, env, ctx).await?;
    let mut usage = store::Usage {
        device_id: Some(device.id),
        feature,
        status: 200,
        latency_ms: 0,
        model: String::new(),
        input_tokens: 0,
        output_tokens: 0,
        neurons: 0.0,
        created_at: now_seconds(),
    };
    let result = async {
        check_rate(env, "AI_LIMIT", &device).await?;
        let body = read_body(&mut req).await?;
        let (prompt, field) = prompt_for(feature, &body)?;
        let completion = ai::complete(env, &prompt).await.map_err(|err| {
            console_error!(
                "{}",
                json!({"event": "ai_failed", "feature": feature, "error": err.to_string()})
            );
            ApiError::new(
                502,
                "The AI service is not available right now. Please try again.",
            )
        })?;
        Ok::<_, ApiError>((completion, field))
    }
    .await;

    usage.latency_ms = now_millis().saturating_sub(started);
    let response = match result {
        Ok((completion, field)) => {
            usage.model.clone_from(&completion.model);
            usage.input_tokens = completion.input_tokens;
            usage.output_tokens = completion.output_tokens;
            usage.neurons = completion.neurons;
            let mut answer = Map::new();
            answer.insert(field.to_string(), Value::String(completion.text));
            Ok(Response::from_json(&answer)?)
        }
        Err(err) => {
            usage.status = err.status;
            Err(err)
        }
    };
    record(env, ctx, usage);
    response
}

async fn link_preview(req: Request, env: &Env, ctx: &Context) -> ApiResult<Response> {
    let started = now_millis();
    let device = authenticate(&req, env, ctx).await?;
    check_rate(env, "PREVIEW_LIMIT", &device).await?;
    let url = req
        .url()?
        .query_pairs()
        .find(|(key, _)| key == "url")
        .map(|(_, value)| value.into_owned())
        .ok_or_else(|| ApiError::new(400, "Which link?"))?;
    if !preview::allowed_url(&url) {
        return Err(ApiError::new(400, "This link can't be previewed."));
    }

    let kv = env.kv("PREVIEWS")?;
    let key = format!("p:{}", auth::sha256_hex(&url));
    let cached = kv.get(&key).text().await?;
    let found = match cached {
        Some(text) => serde_json::from_str::<preview::Preview>(&text).ok(),
        None => {
            let fetched = preview::fetch_preview(&url).await.unwrap_or_else(|err| {
                console_log!(
                    "{}",
                    json!({"event": "preview_failed", "error": err.to_string()})
                );
                None
            });
            // Pages without a preview are remembered for a shorter time.
            let (value, ttl) = match &fetched {
                Some(found) => (serde_json::to_string(found).unwrap_or_default(), 86_400),
                None => ("none".to_string(), 6 * 3600),
            };
            ctx.wait_until(async move {
                let stored = match kv.put(&key, value) {
                    Ok(builder) => builder.expiration_ttl(ttl).execute().await,
                    Err(err) => Err(err),
                };
                if let Err(err) = stored {
                    console_error!(
                        "{}",
                        json!({"event": "preview_cache_failed", "error": err.to_string()})
                    );
                }
            });
            fetched
        }
    };

    let status = if found.is_some() { 200 } else { 204 };
    record(
        env,
        ctx,
        store::Usage {
            device_id: Some(device.id),
            feature: "preview",
            status,
            latency_ms: now_millis().saturating_sub(started),
            model: String::new(),
            input_tokens: 0,
            output_tokens: 0,
            neurons: 0.0,
            created_at: now_seconds(),
        },
    );
    match found {
        Some(found) => Ok(Response::from_json(&found)?),
        None => Ok(Response::empty()?.with_status(204)),
    }
}

/// Stores the usage record after the response is sent.
fn record(env: &Env, ctx: &Context, usage: store::Usage) {
    console_log!(
        "{}",
        json!({"event": "request", "feature": usage.feature, "status": usage.status, "latency_ms": usage.latency_ms, "neurons": usage.neurons})
    );
    let Ok(db) = env.d1("DB") else {
        return;
    };
    ctx.wait_until(async move {
        if let Err(err) = store::record_usage(&db, &usage).await {
            console_error!(
                "{}",
                json!({"event": "usage_failed", "error": err.to_string()})
            );
        }
    });
}

/// What the dashboard shows besides its usual contents.
enum Extra<'a> {
    None,
    /// A device just added, with its token.
    NewToken(&'a str, &'a str),
    /// A member account's new access key.
    NewKey {
        spec: &'a NetworkSpec,
        account: &'a str,
        key: &'a str,
    },
    /// Why the last change didn't happen.
    Notice(&'a str),
}

async fn admin_route(
    mut req: Request,
    env: &Env,
    method: Method,
    path: &str,
    specs: &[NetworkSpec],
) -> ApiResult<Response> {
    let expected = env
        .secret("ADMIN_PASSWORD")
        .map(|secret| secret.to_string())
        .unwrap_or_default();
    let given = auth::basic_password(req.headers().get("Authorization")?.as_deref());
    if !given.is_some_and(|given| auth::password_matches(&given, &expected)) {
        let mut response = Response::error("Sign in to see the dashboard.", 401)?;
        response.headers_mut().set(
            "WWW-Authenticate",
            "Basic realm=\"Chat App Cloud\", charset=\"UTF-8\"",
        )?;
        return Ok(response);
    }

    let db = env.d1("DB")?;
    let now = now_seconds();
    if method == Method::Post
        && let Some(rest) = path.strip_prefix("/admin/networks/")
    {
        same_origin(&req)?;
        return member_route(req, env, &db, now, specs, rest).await;
    }
    match (method, path) {
        (Method::Get, "/admin") => dashboard(env, &db, &req, now, specs, Extra::None).await,
        (Method::Post, "/admin/devices") => {
            same_origin(&req)?;
            let form = req.form_data().await?;
            let name = match form.get("name") {
                Some(FormEntry::Field(name)) => name.trim().chars().take(60).collect::<String>(),
                _ => String::new(),
            };
            let name = if name.is_empty() {
                "Device".to_string()
            } else {
                name
            };
            let token = auth::new_token(&random_bytes()?);
            store::create_device(&db, &name, &auth::sha256_hex(&token), now).await?;
            dashboard(env, &db, &req, now, specs, Extra::NewToken(&name, &token)).await
        }
        (Method::Post, "/admin/network/clear-history") => {
            same_origin(&req)?;
            let form = req.form_data().await?;
            let channel = form_field(&form, "channel");
            // Which network: a private one by its id, or the public one.
            let stub = match form_field(&form, "network").as_str() {
                "" => network_stub(env)?,
                id => private_stub(
                    env,
                    specs
                        .iter()
                        .find(|spec| spec.id == id)
                        .ok_or_else(|| ApiError::new(404, "Not found"))?,
                )?,
            };
            let (status, _) =
                network_call(&stub, "/clear-history", json!({"channel": channel})).await?;
            if status != 200 {
                let notice = "That is not a channel name.";
                return dashboard(env, &db, &req, now, specs, Extra::Notice(notice)).await;
            }
            let mut url = req.url()?;
            url.set_path("/admin");
            Ok(see_other(&url)?)
        }
        (Method::Post, path)
            if path.starts_with("/admin/devices/") && path.ends_with("/revoke") =>
        {
            same_origin(&req)?;
            let id: i64 = path
                .trim_start_matches("/admin/devices/")
                .trim_end_matches("/revoke")
                .parse()
                .map_err(|_| ApiError::new(404, "Not found"))?;
            store::revoke_device(&db, id, now).await?;
            let mut url = req.url()?;
            url.set_path("/admin");
            Ok(see_other(&url)?)
        }
        _ => Err(ApiError::new(404, "Not found")),
    }
}

/// The owner's changes to a private network's members:
/// `<id>/members` adds one, `<id>/members/<name>/<key|role|remove>` changes one.
async fn member_route(
    mut req: Request,
    env: &Env,
    db: &D1Database,
    now: i64,
    specs: &[NetworkSpec],
    rest: &str,
) -> ApiResult<Response> {
    let parts: Vec<&str> = rest.split('/').collect();
    let not_found = || ApiError::new(404, "Not found");
    let spec = specs
        .iter()
        .find(|spec| Some(spec.id.as_str()) == parts.first().copied())
        .ok_or_else(not_found)?;
    let stub = private_stub(env, spec)?;
    let form = req.form_data().await?;
    let (status, answer, shows_key) = match parts.as_slice() {
        [_, "members"] => {
            let body = json!({"name": form_field(&form, "name"), "oper": !form_field(&form, "oper").is_empty()});
            let (status, answer) = network_call(&stub, "/members/add", body).await?;
            (status, answer, true)
        }
        [_, "members", name, "key"] => {
            let (status, answer) =
                network_call(&stub, "/members/key", json!({"name": name})).await?;
            (status, answer, true)
        }
        [_, "members", name, "role"] => {
            let body = json!({"name": name, "oper": form_field(&form, "oper") == "1"});
            let (status, answer) = network_call(&stub, "/members/role", body).await?;
            (status, answer, false)
        }
        [_, "members", name, "remove"] => {
            let (status, answer) =
                network_call(&stub, "/members/remove", json!({"name": name})).await?;
            (status, answer, false)
        }
        _ => return Err(not_found()),
    };
    if status != 200 {
        let notice = answer["error"]
            .as_str()
            .unwrap_or("That didn't work. Please try again.")
            .to_string();
        return dashboard(env, db, &req, now, specs, Extra::Notice(&notice)).await;
    }
    if shows_key {
        let account = answer["name"].as_str().unwrap_or_default().to_string();
        let key = answer["key"].as_str().unwrap_or_default().to_string();
        let extra = Extra::NewKey {
            spec,
            account: &account,
            key: &key,
        };
        return dashboard(env, db, &req, now, specs, extra).await;
    }
    let mut url = req.url()?;
    url.set_path("/admin");
    Ok(see_other(&url)?)
}

async fn dashboard(
    env: &Env,
    db: &D1Database,
    req: &Request,
    now: i64,
    specs: &[NetworkSpec],
    extra: Extra<'_>,
) -> ApiResult<Response> {
    let stats = store::stats(db, now).await?;
    let model = env
        .var("AI_MODEL")
        .map(|var| var.to_string())
        .unwrap_or_default();
    let report = network_report(network_stub(env)).await;
    let host = req.url()?.host_str().unwrap_or_default().to_string();
    let address = format!("wss://{host}/irc");
    let mut private_reports = Vec::with_capacity(specs.len());
    for spec in specs {
        private_reports.push(network_report(private_stub(env, spec)).await);
    }
    let addresses: Vec<String> = specs.iter().map(NetworkSpec::address).collect();
    let private = specs
        .iter()
        .zip(&private_reports)
        .zip(&addresses)
        .map(|((spec, report), address)| admin::PrivateNetwork {
            id: &spec.id,
            name: &spec.name,
            address,
            report: report.as_ref(),
        })
        .collect();
    let new_key_address;
    let mut page = admin::Dashboard {
        stats: &stats,
        model: &model,
        version: crate::VERSION,
        network: report.as_ref().map(|report| (report, address.as_str())),
        private,
        new_token: None,
        new_key: None,
        notice: None,
        now,
    };
    match extra {
        Extra::None => {}
        Extra::NewToken(name, token) => page.new_token = Some((name, token)),
        Extra::NewKey { spec, account, key } => {
            new_key_address = spec.address();
            page.new_key = Some(admin::NewKey {
                network: &spec.name,
                address: &new_key_address,
                account,
                key,
            });
        }
        Extra::Notice(text) => page.notice = Some(text),
    }
    let mut response = Response::from_html(admin::page(&page))?;
    response.headers_mut().set(
        "Content-Security-Policy",
        "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
    )?;
    Ok(response)
}

/// A redirect back to a page after a form. Built by hand: the runtime's own
/// redirect responses can't take the headers every response gets.
fn see_other(url: &worker::Url) -> worker::Result<Response> {
    let headers = worker::Headers::new();
    headers.set("Location", url.as_str())?;
    Ok(Response::empty()?.with_status(303).with_headers(headers))
}

/// Browsers send the dashboard password to any site's form, so changes must
/// come from the dashboard itself.
fn same_origin(req: &Request) -> ApiResult<()> {
    let expected = req.url()?.origin().ascii_serialization();
    match req.headers().get("Origin")? {
        Some(origin) if origin == expected => Ok(()),
        _ => Err(ApiError::new(
            403,
            "This change must be made from the dashboard.",
        )),
    }
}

/// 32 bytes from the runtime's cryptographic random source.
pub(crate) fn random_bytes() -> worker::Result<[u8; 32]> {
    let crypto = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("crypto"))?;
    let get_random_values: js_sys::Function =
        js_sys::Reflect::get(&crypto, &JsValue::from_str("getRandomValues"))?.dyn_into()?;
    let array = js_sys::Uint8Array::new_with_length(32);
    get_random_values.call1(&crypto, &array)?;
    let mut bytes = [0u8; 32];
    array.copy_to(&mut bytes);
    Ok(bytes)
}
