//! Client for the cloud companion service: catch-up summaries, translation,
//! the assistant and link previews. Calls run on the network runtime.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One line of conversation sent for context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudLine {
    pub time: String,
    pub nick: String,
    pub text: String,
}

/// What a link points to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Preview {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub site: String,
}

impl Preview {
    /// One line for the conversation: "Title · site — description". The site
    /// is the page's own name, or the link's host, so it is clear which link
    /// the preview belongs to.
    pub fn summary_line(&self) -> String {
        let site = if self.site.is_empty() {
            host(&self.url)
        } else {
            self.site.clone()
        };
        let mut line = self.title.clone();
        if !site.is_empty() && !self.title.to_lowercase().contains(&site.to_lowercase()) {
            line.push_str(&format!(" · {site}"));
        }
        if !self.description.is_empty() {
            line.push_str(&format!(" — {}", self.description));
        }
        line
    }
}

/// "doc.rust-lang.org" from "https://www.doc.rust-lang.org/x".
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// A failed request, explained for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudError(pub String);

impl fmt::Display for CloudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CloudError {}

#[derive(Debug, Clone)]
pub struct CloudClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

/// Whether the address is usable: encrypted, or on this computer.
pub fn valid_service_url(url: &str) -> bool {
    let url = url.trim();
    url.starts_with("https://")
        || url.starts_with("http://127.0.0.1")
        || url.starts_with("http://localhost")
}

impl CloudClient {
    /// A client for the service at `base_url`, or `None` when the address
    /// or token is missing or unusable.
    pub fn new(base_url: &str, token: &str) -> Option<Self> {
        let base = base_url.trim().trim_end_matches('/');
        let token = token.trim();
        if !valid_service_url(base) || token.is_empty() || token.contains(char::is_whitespace) {
            return None;
        }
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .user_agent(format!("ChatApp/{}", crate::VERSION))
            .build()
            .ok()?;
        Some(Self {
            http,
            base: base.to_string(),
            token: token.to_string(),
        })
    }

    /// The name this device is registered under; checks the address and token.
    pub async fn me(&self) -> Result<String, CloudError> {
        let answer = self.send(self.http.get(self.url("/v1/me"))).await?;
        text_field(&answer, "device")
    }

    pub async fn summarize(
        &self,
        conversation: &str,
        lines: &[CloudLine],
        nick: &str,
        language: &str,
    ) -> Result<String, CloudError> {
        let body = json!({"conversation": conversation, "lines": lines, "nick": nick, "language": language});
        let answer = self
            .send(self.http.post(self.url("/v1/summarize")).json(&body))
            .await?;
        text_field(&answer, "summary")
    }

    pub async fn translate(&self, text: &str, target: &str) -> Result<String, CloudError> {
        let body = json!({"text": text, "target": target});
        let answer = self
            .send(self.http.post(self.url("/v1/translate")).json(&body))
            .await?;
        text_field(&answer, "translation")
    }

    pub async fn ask(
        &self,
        question: &str,
        conversation: &str,
        lines: &[CloudLine],
        nick: &str,
    ) -> Result<String, CloudError> {
        let body = json!({"question": question, "conversation": conversation, "lines": lines, "nick": nick});
        let answer = self
            .send(self.http.post(self.url("/v1/ask")).json(&body))
            .await?;
        text_field(&answer, "answer")
    }

    /// The preview of a link, or `None` when the page has none.
    pub async fn preview(&self, link: &str) -> Result<Option<Preview>, CloudError> {
        let request = self
            .http
            .get(self.url("/v1/preview"))
            .query(&[("url", link)]);
        let answer = self.send(request).await?;
        if answer.is_null() {
            return Ok(None);
        }
        serde_json::from_value(answer)
            .map(Some)
            .map_err(|_| CloudError("The cloud service sent an unexpected answer.".into()))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Sends a request; returns the JSON answer (`null` for an empty one).
    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Value, CloudError> {
        let response = request
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|err| CloudError(describe_transport_error(&err)))?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|err| CloudError(describe_transport_error(&err)))?;
        if (200..300).contains(&status) {
            if body.is_empty() {
                return Ok(Value::Null);
            }
            return serde_json::from_slice(&body)
                .map_err(|_| CloudError("The cloud service sent an unexpected answer.".into()));
        }
        Err(CloudError(error_message(status, &body)))
    }
}

fn text_field(answer: &Value, field: &str) -> Result<String, CloudError> {
    answer
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| CloudError("The cloud service sent an unexpected answer.".into()))
}

fn describe_transport_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "The cloud service took too long to answer.".into()
    } else if err.is_connect() {
        "Can't reach the cloud service. Check the address in Preferences and your connection."
            .into()
    } else {
        format!("The cloud service could not be reached: {err}")
    }
}

/// The message for a failed request: the service's own words when it sent
/// some, or a description of the status.
pub fn error_message(status: u16, body: &[u8]) -> String {
    if let Some(message) = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
    {
        return message;
    }
    match status {
        401 | 403 => "The cloud service refused the device token. Check it in Preferences.".into(),
        404 => "There is no cloud service at this address. Check it in Preferences.".into(),
        429 => "Too many requests. Wait a minute and try again.".into(),
        500..=599 => "The cloud service has a problem right now. Try again later.".into(),
        _ => format!("The cloud service answered with status {status}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_a_secure_address_and_a_token() {
        assert!(CloudClient::new("https://cloud.example.net/", "cat_abc").is_some());
        assert!(CloudClient::new("http://127.0.0.1:8787", "cat_abc").is_some());
        assert!(CloudClient::new("http://cloud.example.net", "cat_abc").is_none());
        assert!(CloudClient::new("https://cloud.example.net", "").is_none());
        assert!(CloudClient::new("https://cloud.example.net", "two words").is_none());
        assert!(CloudClient::new("", "cat_abc").is_none());
    }

    #[test]
    fn explains_errors() {
        assert_eq!(
            error_message(429, br#"{"error":"Slow down."}"#),
            "Slow down."
        );
        assert!(error_message(401, b"").contains("device token"));
        assert!(error_message(503, b"<html>").contains("problem"));
        assert_eq!(
            error_message(418, b""),
            "The cloud service answered with status 418."
        );
    }

    #[test]
    fn writes_preview_lines() {
        let preview = Preview {
            url: "https://www.rust-lang.org".into(),
            title: "Rust Programming Language".into(),
            description: "Reliable and efficient software.".into(),
            site: "Rust".into(),
        };
        assert_eq!(
            preview.summary_line(),
            "Rust Programming Language — Reliable and efficient software."
        );
        let unnamed = Preview {
            url: "https://doc.rust-lang.org/reference/".into(),
            title: "Closure expressions".into(),
            description: String::new(),
            site: String::new(),
        };
        assert_eq!(
            unnamed.summary_line(),
            "Closure expressions · doc.rust-lang.org"
        );
        assert_eq!(
            host("https://user@www.example.com:8443/path?q"),
            "example.com"
        );
        let other = Preview {
            site: "GitHub".into(),
            title: "bobvasic/chat-app".into(),
            description: String::new(),
            ..preview
        };
        assert_eq!(other.summary_line(), "bobvasic/chat-app · GitHub");
    }
}
