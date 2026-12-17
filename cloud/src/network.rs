//! The Chat App network in the runtime: one Durable Object holds every
//! client's WebSocket and runs the IRC server in `irc`.
//!
//! The object sleeps while nobody is talking; its sockets stay open. Each
//! connection's record rides along with its socket as an attachment, and
//! channels and history live in the object's own SQLite database, so a
//! woken object rebuilds the network exactly as it was.

use std::cell::RefCell;
use std::collections::HashMap;

use serde::Deserialize;
use serde_json::json;
use wasm_bindgen::{JsCast, JsValue};
use worker::{
    Date, DurableObject, Env, Method, Request, Response, Result, SqlStorage, SqlStorageValue,
    State, WebSocket, WebSocketIncomingMessage, WebSocketPair, console_error, console_log,
    durable_object,
};

use crate::irc::{self, Action, Channel, Config, Conn, ConnId, Entry, History, Network, Report};

/// How often the network checks on silent clients while anyone is connected.
const TICK_MS: i64 = 60_000;
/// Largest WebSocket message accepted; IRC lines are far shorter.
const MAX_FRAME: usize = 16 * 1024;

const MOTD: &[&str] = &[
    "Welcome to the Chat App network.",
    "",
    "Start in #chat-app, or /join any #channel you like.",
    "Channels remember the last 90 days of conversation: join one to read it.",
    "Be kind. No spam, no flooding, nothing illegal.",
];

fn now_ms() -> i64 {
    Date::now().as_millis() as i64
}

#[durable_object]
pub struct IrcNetwork {
    state: State,
    env: Env,
    inner: RefCell<Inner>,
}

struct Inner {
    network: Network,
    /// Open sockets, and whether each uses binary frames.
    sockets: HashMap<ConnId, (WebSocket, bool)>,
}

impl DurableObject for IrcNetwork {
    fn new(state: State, env: Env) -> Self {
        let sql = state.storage().sql();
        create_tables(&sql);
        let mut sockets = HashMap::new();
        let mut conns = Vec::new();
        for ws in state.get_websockets() {
            let record = ws
                .deserialize_attachment::<String>()
                .ok()
                .flatten()
                .and_then(|json| serde_json::from_str::<Conn>(&json).ok());
            match record {
                Some(conn) => {
                    sockets.insert(conn.id, (ws, conn.binary));
                    conns.push(conn);
                }
                None => {
                    let _ = ws.close(Some(1011), Some("Please reconnect"));
                }
            }
        }
        let channels = load_channels(&sql);
        let max_users = read_meta(&sql, "max_users").unwrap_or(0) as usize;
        console_log!(
            "{}",
            json!({"event": "irc_wake", "connections": conns.len(), "channels": channels.len()})
        );
        let mut network = Network::restore(
            config(&env),
            Box::new(SqlHistory { sql }),
            conns,
            channels,
            max_users,
            now_ms(),
        );
        network.set_salt(random_u32());
        Self {
            state,
            env,
            inner: RefCell::new(Inner { network, sockets }),
        }
    }

    async fn fetch(&self, mut req: Request) -> Result<Response> {
        match req.path().as_str() {
            "/irc" => self.accept(&req).await,
            "/report" => self.report(),
            "/clear-history" if req.method() == Method::Post => {
                let body: ClearHistory = req.json().await?;
                self.clear_history(&body.channel)
            }
            _ => Response::error("Not found", 404),
        }
    }

    async fn websocket_message(
        &self,
        ws: WebSocket,
        message: WebSocketIncomingMessage,
    ) -> Result<()> {
        let Some(id) = self.conn_id(&ws) else {
            let _ = ws.close(Some(1011), Some("Please reconnect"));
            return Ok(());
        };
        let text = match message {
            WebSocketIncomingMessage::String(text) => text,
            WebSocketIncomingMessage::Binary(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        };
        let now = now_ms();
        let mut inner = self.inner.borrow_mut();
        if text.len() > MAX_FRAME {
            inner
                .network
                .handle_line(id, "QUIT :Message too large", now);
        } else {
            // One line per message, but tolerate clients that send several.
            for line in text.split(['\r', '\n']).filter(|line| !line.is_empty()) {
                inner.network.handle_line(id, line, now);
            }
        }
        self.flush(&mut inner);
        Ok(())
    }

    async fn websocket_close(
        &self,
        ws: WebSocket,
        _code: usize,
        _reason: String,
        _was_clean: bool,
    ) -> Result<()> {
        self.gone(&ws, "Connection closed");
        Ok(())
    }

    async fn websocket_error(&self, ws: WebSocket, _error: worker::Error) -> Result<()> {
        self.gone(&ws, "Connection error");
        Ok(())
    }

    async fn alarm(&self) -> Result<Response> {
        let busy = {
            let mut inner = self.inner.borrow_mut();
            inner.network.tick(now_ms());
            self.flush(&mut inner);
            inner.network.has_connections()
        };
        if busy {
            self.state.storage().set_alarm(TICK_MS).await?;
        }
        Response::ok("ok")
    }
}

impl IrcNetwork {
    async fn accept(&self, req: &Request) -> Result<Response> {
        let offered = req
            .headers()
            .get("Sec-WebSocket-Protocol")?
            .unwrap_or_default();
        // The client lists subprotocols in order of preference.
        let protocol = offered
            .split(',')
            .map(str::trim)
            .find(|p| *p == "text.ircv3.net" || *p == "binary.ircv3.net")
            .map(str::to_string);
        let binary = protocol.as_deref() == Some("binary.ircv3.net");
        let address = req
            .headers()
            .get("CF-Connecting-IP")?
            .unwrap_or_else(|| "unknown".into());
        let key = self
            .env
            .secret("IRC_CLOAK_KEY")
            .map(|secret| secret.to_string())
            .unwrap_or_else(|_| {
                console_error!("{}", json!({"event": "irc_cloak_key_missing"}));
                "chat-app".to_string()
            });
        let host = irc::text::cloak(&key, &address);

        let pair = WebSocketPair::new()?;
        let id = next_conn_id(&self.state.storage().sql())?;
        self.state
            .accept_websocket_with_tags(&pair.server, &[&format!("conn:{id}")]);
        {
            let mut inner = self.inner.borrow_mut();
            inner.sockets.insert(id, (pair.server.clone(), binary));
            inner.network.connect(id, &host, binary, now_ms());
            self.flush(&mut inner);
        }
        let storage = self.state.storage();
        if storage.get_alarm().await?.is_none() {
            storage.set_alarm(TICK_MS).await?;
        }
        let mut response = Response::from_websocket(pair.client)?;
        if let Some(protocol) = protocol {
            response
                .headers_mut()
                .set("Sec-WebSocket-Protocol", &protocol)?;
        }
        Ok(response)
    }

    fn report(&self) -> Result<Response> {
        let inner = self.inner.borrow();
        let sql = self.state.storage().sql();
        let day_ago = now_ms() - 86_400_000;
        let count = |query: &str, args: Vec<SqlStorageValue>| -> u64 {
            sql.exec(query, args)
                .and_then(|cursor| cursor.one::<CountRow>())
                .map(|row| row.n.max(0) as u64)
                .unwrap_or(0)
        };
        let report = Report {
            stats: inner.network.stats(),
            channels: inner.network.channel_summaries(),
            messages_day: count(
                "SELECT count(*) AS n FROM history WHERE time >= ?",
                vec![day_ago.into()],
            ),
            messages_stored: count("SELECT count(*) AS n FROM history", vec![]),
            storage_bytes: sql.database_size() as u64,
            ..Report::default()
        };
        Response::from_json(&report)
    }

    /// Deletes everything said in a channel, for the owner.
    fn clear_history(&self, channel: &str) -> Result<Response> {
        let channel = channel.trim();
        if !irc::text::valid_channel(channel) {
            return Response::error("That is not a channel name.", 400);
        }
        let key = irc::text::fold(channel);
        let sql = self.state.storage().sql();
        let removed = sql
            .exec(
                "SELECT count(*) AS n FROM history WHERE target = ?",
                vec![key.clone().into()],
            )?
            .one::<CountRow>()?
            .n;
        sql.exec("DELETE FROM history WHERE target = ?", vec![key.into()])?;
        console_log!(
            "{}",
            json!({"event": "irc_history_cleared", "channel": channel, "removed": removed})
        );
        Response::from_json(&json!({"removed": removed}))
    }

    /// The connection a socket belongs to, from the tag it was accepted with.
    fn conn_id(&self, ws: &WebSocket) -> Option<ConnId> {
        self.state
            .get_tags(ws)
            .iter()
            .find_map(|tag| tag.strip_prefix("conn:")?.parse().ok())
    }

    fn gone(&self, ws: &WebSocket, reason: &str) {
        let Some(id) = self.conn_id(ws) else {
            return;
        };
        let mut inner = self.inner.borrow_mut();
        inner.sockets.remove(&id);
        inner.network.disconnect(id, reason, now_ms());
        self.flush(&mut inner);
    }

    /// Carries out what the network asked for, then saves what changed.
    fn flush(&self, inner: &mut Inner) {
        // A failed send disconnects that client, which can create more work.
        for _ in 0..4 {
            let actions = inner.network.take_actions();
            if actions.is_empty() {
                break;
            }
            let mut broken = Vec::new();
            for action in actions {
                match action {
                    Action::Send(id, line) => {
                        if let Some((ws, binary)) = inner.sockets.get(&id) {
                            let sent = if *binary {
                                ws.send_with_bytes(line.as_bytes())
                            } else {
                                ws.send_with_str(&line)
                            };
                            if sent.is_err() {
                                broken.push(id);
                            }
                        }
                    }
                    Action::Close(id) => {
                        if let Some((ws, _)) = inner.sockets.remove(&id) {
                            let _ = ws.close(Some(1000), Some("Closing link"));
                        }
                    }
                }
            }
            for id in broken {
                inner.sockets.remove(&id);
                inner.network.disconnect(id, "Connection lost", now_ms());
            }
        }

        let dirty = inner.network.take_dirty();
        for id in dirty.conns {
            if let (Some(conn), Some((ws, _))) = (inner.network.conn(id), inner.sockets.get(&id))
                && let Ok(json) = serde_json::to_string(conn)
                && let Err(err) = ws.serialize_attachment(json)
            {
                log_error("irc_save_conn", &err);
            }
        }
        let sql = self.state.storage().sql();
        for key in dirty.channels {
            let result = match inner.network.channel(&key) {
                Some(channel) => serde_json::to_string(channel)
                    .map_err(|err| worker::Error::RustError(err.to_string()))
                    .and_then(|data| {
                        sql.exec(
                            "INSERT INTO channels (name, data) VALUES (?, ?) \
                             ON CONFLICT(name) DO UPDATE SET data = excluded.data",
                            vec![key.clone().into(), data.into()],
                        )
                    }),
                None => sql.exec("DELETE FROM channels WHERE name = ?", vec![key.into()]),
            };
            if let Err(err) = result {
                log_error("irc_save_channel", &err);
            }
        }
        if dirty.meta {
            let max = inner.network.max_users().to_string();
            if let Err(err) = sql.exec(
                "INSERT INTO meta (key, value) VALUES ('max_users', ?) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                vec![max.into()],
            ) {
                log_error("irc_save_meta", &err);
            }
        }
    }
}

fn config(env: &Env) -> Config {
    let var = |name: &str| {
        env.var(name)
            .map(|v| v.to_string())
            .ok()
            .filter(|v| !v.is_empty())
    };
    let secret = |name: &str| {
        env.secret(name)
            .map(|v| v.to_string())
            .ok()
            .filter(|v| !v.is_empty())
    };
    Config {
        server_name: var("IRC_SERVER_NAME").unwrap_or_else(|| "irc.chatapp".into()),
        network_name: var("IRC_NETWORK_NAME").unwrap_or_else(|| "ChatApp".into()),
        version: format!("chat-app-{}", crate::VERSION),
        created: var("IRC_CREATED").unwrap_or_else(|| "2026-12-17".into()),
        motd: MOTD.iter().map(|line| (*line).to_string()).collect(),
        password: secret("IRC_PASSWORD"),
        oper: secret("IRC_OPER_PASSWORD").map(|password| ("admin".to_string(), password)),
        max_per_address: 5,
        permanent_channels: vec![(
            "#chat-app".into(),
            "Welcome to the Chat App network · Be kind · /join any #channel you like".into(),
        )],
        history_days: 90,
        members_only: false,
        member_host: String::new(),
    }
}

fn log_error(event: &str, err: &worker::Error) {
    console_error!("{}", json!({"event": event, "error": err.to_string()}));
}

fn create_tables(sql: &SqlStorage) {
    let statements = [
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        "CREATE TABLE IF NOT EXISTS channels (name TEXT PRIMARY KEY, data TEXT NOT NULL)",
        "CREATE TABLE IF NOT EXISTS history (\
            id INTEGER PRIMARY KEY AUTOINCREMENT, \
            target TEXT NOT NULL, \
            msgid TEXT NOT NULL, \
            time INTEGER NOT NULL, \
            source TEXT NOT NULL, \
            command TEXT NOT NULL, \
            display_target TEXT NOT NULL, \
            text TEXT NOT NULL, \
            tags TEXT NOT NULL DEFAULT '')",
        "CREATE INDEX IF NOT EXISTS history_by_target ON history (target, id)",
        "CREATE INDEX IF NOT EXISTS history_by_time ON history (time)",
        "CREATE INDEX IF NOT EXISTS history_by_msgid ON history (msgid)",
    ];
    for statement in statements {
        if let Err(err) = sql.exec(statement, None) {
            log_error("irc_create_tables", &err);
        }
    }
}

#[derive(Deserialize)]
struct ClearHistory {
    channel: String,
}

#[derive(Deserialize)]
struct DataRow {
    data: String,
}

#[derive(Deserialize)]
struct ValueRow {
    value: String,
}

#[derive(Deserialize)]
struct CountRow {
    n: i64,
}

#[derive(Deserialize)]
struct IdRow {
    id: Option<i64>,
}

#[derive(Deserialize)]
struct TimeRow {
    time: Option<i64>,
}

fn load_channels(sql: &SqlStorage) -> Vec<Channel> {
    let rows = sql
        .exec("SELECT data FROM channels", None)
        .and_then(|cursor| cursor.to_array::<DataRow>());
    match rows {
        Ok(rows) => rows
            .into_iter()
            .filter_map(|row| serde_json::from_str(&row.data).ok())
            .collect(),
        Err(err) => {
            log_error("irc_load_channels", &err);
            Vec::new()
        }
    }
}

fn read_meta(sql: &SqlStorage, key: &str) -> Option<i64> {
    sql.exec("SELECT value FROM meta WHERE key = ?", vec![key.into()])
        .and_then(|cursor| cursor.to_array::<ValueRow>())
        .ok()?
        .first()?
        .value
        .parse()
        .ok()
}

fn next_conn_id(sql: &SqlStorage) -> Result<ConnId> {
    let rows = sql
        .exec(
            "INSERT INTO meta (key, value) VALUES ('next_conn', '1') \
             ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + 1 \
             RETURNING value",
            None,
        )?
        .to_array::<ValueRow>()?;
    rows.first()
        .and_then(|row| row.value.parse().ok())
        .ok_or_else(|| worker::Error::RustError("no connection id".into()))
}

fn random_u32() -> u32 {
    let fill = || -> std::result::Result<u32, JsValue> {
        let crypto = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("crypto"))?;
        let get_random_values: js_sys::Function =
            js_sys::Reflect::get(&crypto, &JsValue::from_str("getRandomValues"))?.dyn_into()?;
        let array = js_sys::Uint32Array::new_with_length(1);
        get_random_values.call1(&crypto, &array)?;
        Ok(array.get_index(0))
    };
    fill().unwrap_or_else(|_| (Date::now().as_millis() & 0xffff_ffff) as u32)
}

/// Channel history in the object's SQLite database.
struct SqlHistory {
    sql: SqlStorage,
}

#[derive(Deserialize)]
struct HistoryRow {
    id: i64,
    target: String,
    msgid: String,
    time: i64,
    source: String,
    command: String,
    display_target: String,
    text: String,
    tags: String,
}

impl From<HistoryRow> for Entry {
    fn from(row: HistoryRow) -> Self {
        Entry {
            id: row.id,
            target: row.target,
            msgid: row.msgid,
            time: row.time,
            source: row.source,
            command: row.command,
            display_target: row.display_target,
            text: row.text,
            tags: row.tags,
        }
    }
}

impl SqlHistory {
    fn id(&self, query: &str, args: Vec<SqlStorageValue>) -> Option<i64> {
        match self
            .sql
            .exec(query, args)
            .and_then(|cursor| cursor.to_array::<IdRow>())
        {
            Ok(rows) => rows.first().and_then(|row| row.id),
            Err(err) => {
                log_error("irc_history_read", &err);
                None
            }
        }
    }
}

impl History for SqlHistory {
    fn append(&mut self, entry: Entry) -> i64 {
        let args: Vec<SqlStorageValue> = vec![
            entry.target.into(),
            entry.msgid.into(),
            entry.time.into(),
            entry.source.into(),
            entry.command.into(),
            entry.display_target.into(),
            entry.text.into(),
            entry.tags.into(),
        ];
        self.id(
            "INSERT INTO history (target, msgid, time, source, command, display_target, text, tags) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            args,
        )
        .unwrap_or(0)
    }

    fn id_of(&self, target: &str, msgid: &str) -> Option<i64> {
        self.id(
            "SELECT id FROM history WHERE target = ? AND msgid = ? LIMIT 1",
            vec![target.into(), msgid.into()],
        )
    }

    fn last_id_until(&self, target: &str, time: i64) -> i64 {
        self.id(
            "SELECT max(id) AS id FROM history WHERE target = ? AND time <= ?",
            vec![target.into(), time.into()],
        )
        .unwrap_or(0)
    }

    fn first_id_from(&self, target: &str, time: i64) -> i64 {
        self.id(
            "SELECT min(id) AS id FROM history WHERE target = ? AND time >= ?",
            vec![target.into(), time.into()],
        )
        .unwrap_or(i64::MAX)
    }

    fn range(
        &self,
        target: &str,
        after: i64,
        before: i64,
        limit: usize,
        newest_first: bool,
    ) -> Vec<Entry> {
        let mut query = String::from("SELECT * FROM history WHERE target = ? AND id > ?");
        let mut args: Vec<SqlStorageValue> = vec![target.into(), after.into()];
        if before != i64::MAX {
            query.push_str(" AND id < ?");
            args.push(before.into());
        }
        query.push_str(if newest_first {
            " ORDER BY id DESC LIMIT ?"
        } else {
            " ORDER BY id ASC LIMIT ?"
        });
        args.push((limit as i64).into());
        match self
            .sql
            .exec(&query, args)
            .and_then(|cursor| cursor.to_array::<HistoryRow>())
        {
            Ok(rows) => rows.into_iter().map(Entry::from).collect(),
            Err(err) => {
                log_error("irc_history_read", &err);
                Vec::new()
            }
        }
    }

    fn latest_time(&self, target: &str) -> Option<i64> {
        self.sql
            .exec(
                "SELECT max(time) AS time FROM history WHERE target = ?",
                vec![target.into()],
            )
            .and_then(|cursor| cursor.to_array::<TimeRow>())
            .ok()?
            .first()?
            .time
    }

    fn prune(&mut self, before_time: i64) {
        if let Err(err) = self.sql.exec(
            "DELETE FROM history WHERE time < ?",
            vec![before_time.into()],
        ) {
            log_error("irc_history_prune", &err);
        }
    }
}
