//! Link previews: title, description and site name from a page's head.
//! Fetching happens here so the user's own address is never shown to the
//! sites behind the links.

use serde::{Deserialize, Serialize};

/// Bytes of a page read at most; the head is near the top.
pub const MAX_PAGE_BYTES: usize = 256 * 1024;
const MAX_TITLE_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 300;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub site: String,
    #[serde(default)]
    pub image: String,
}

/// Whether a link may be fetched: web addresses only, no local or private hosts.
pub fn allowed_url(url: &str) -> bool {
    if url.len() > 2048 {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(stripped) = host_port.strip_prefix('[') {
        stripped.split(']').next().unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    if host.is_empty() || !host.contains(['.', ':']) {
        return false;
    }
    let local_names = [
        "localhost",
        ".local",
        ".internal",
        ".localhost",
        ".lan",
        ".home.arpa",
    ];
    if local_names
        .iter()
        .any(|name| host == name.trim_start_matches('.') || host.ends_with(name))
    {
        return false;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                !(v4.is_private()
                    || v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_documentation()
                    || v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64)
            }
            std::net::IpAddr::V6(v6) => {
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80)
            }
        };
    }
    true
}

/// Extracts the preview from the start of an HTML page.
pub fn parse_html(url: &str, html: &str) -> Option<Preview> {
    let head = match find_ignore_case(html, "</head") {
        Some(end) => &html[..end],
        None => html,
    };
    let mut preview = Preview {
        url: url.to_string(),
        ..Preview::default()
    };
    let mut plain_description = String::new();
    let mut twitter_title = String::new();
    for tag in tags(head, "meta") {
        let key = attribute(tag, "property")
            .or_else(|| attribute(tag, "name"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let Some(content) = attribute(tag, "content") else {
            continue;
        };
        let content = decode_entities(&content);
        match key.as_str() {
            "og:title" => preview.title = content,
            "og:description" => preview.description = content,
            "og:site_name" => preview.site = content,
            "og:image" | "og:image:url" if preview.image.is_empty() => preview.image = content,
            "twitter:title" => twitter_title = content,
            "description" => plain_description = content,
            _ => {}
        }
    }
    if preview.title.is_empty() {
        preview.title = if twitter_title.is_empty() {
            title_element(head)
        } else {
            twitter_title
        };
    }
    if preview.description.is_empty() {
        preview.description = plain_description;
    }
    preview.title = tidy(&preview.title, MAX_TITLE_CHARS);
    preview.description = tidy(&preview.description, MAX_DESCRIPTION_CHARS);
    preview.site = tidy(&preview.site, 80);
    if !preview.image.starts_with("https://") {
        preview.image.clear();
    }
    (!preview.title.is_empty()).then_some(preview)
}

fn title_element(head: &str) -> String {
    let Some(start) = find_ignore_case(head, "<title") else {
        return String::new();
    };
    let Some(open_end) = head[start..].find('>') else {
        return String::new();
    };
    let body = &head[start + open_end + 1..];
    let end = find_ignore_case(body, "</title").unwrap_or(body.len());
    decode_entities(&body[..end])
}

/// Every `<name ...>` tag in the text, as the text between `<` and `>`.
fn tags<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let opening = format!("<{name}");
    let mut from = 0;
    while let Some(position) = find_ignore_case(&html[from..], &opening) {
        let start = from + position;
        let after = html[start + opening.len()..].chars().next();
        let Some(length) = html[start..].find('>') else {
            break;
        };
        if after.is_some_and(|c| c.is_whitespace() || c == '/') {
            found.push(&html[start + 1..start + length]);
        }
        from = start + length + 1;
    }
    found
}

/// The value of attribute `name` in a tag, quoted or not.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(position) = lower[from..].find(name) {
        let start = from + position;
        let before_ok = lower[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        let rest = lower[start + name.len()..].trim_start();
        if before_ok && rest.starts_with('=') {
            let value_start = tag.len() - rest.len() + 1;
            let value = tag[value_start..].trim_start();
            return Some(match value.chars().next() {
                Some(quote @ ('"' | '\'')) => value[1..]
                    .split(quote)
                    .next()
                    .unwrap_or_default()
                    .to_string(),
                _ => value
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or_default()
                    .to_string(),
            });
        }
        from = start + name.len();
    }
    None
}

fn find_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let needle = needle.to_ascii_lowercase();
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

/// Decodes the HTML entities that appear in titles and descriptions.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semicolon) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semicolon];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[semicolon + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// One line, trimmed, at most `max` characters.
fn tidy(text: &str, max: usize) -> String {
    let single: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match single.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", single[..cut].trim_end()),
        None => single,
    }
}

#[cfg(target_arch = "wasm32")]
pub use runtime::fetch_preview;

#[cfg(target_arch = "wasm32")]
mod runtime {
    use super::{MAX_PAGE_BYTES, Preview, parse_html};
    use futures_util::StreamExt;
    use futures_util::future::{Either, select};
    use std::time::Duration;
    use worker::{Delay, Fetch, Headers, Method, Request, RequestInit, Result};

    const TIMEOUT: Duration = Duration::from_secs(6);

    /// Fetches the page and reads its head, giving up after a few seconds.
    pub async fn fetch_preview(url: &str) -> Result<Option<Preview>> {
        let work = Box::pin(fetch_and_parse(url));
        let timeout = Box::pin(Delay::from(TIMEOUT));
        match select(work, timeout).await {
            Either::Left((result, _)) => result,
            Either::Right(_) => Ok(None),
        }
    }

    async fn fetch_and_parse(url: &str) -> Result<Option<Preview>> {
        let headers = Headers::new();
        headers.set(
            "User-Agent",
            "Mozilla/5.0 (compatible; ChatAppPreview/1.0; +https://github.com/bobvasic/chat-app)",
        )?;
        headers.set("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.5")?;
        headers.set("Accept-Language", "en;q=0.9, *;q=0.5")?;
        let mut init = RequestInit::new();
        init.with_method(Method::Get).with_headers(headers);
        let request = Request::new_with_init(url, &init)?;
        let mut response = Fetch::Request(request).send().await?;
        if response.status_code() >= 400 {
            return Ok(None);
        }
        let content_type = response.headers().get("content-type")?.unwrap_or_default();
        if !content_type.to_ascii_lowercase().contains("html") {
            return Ok(None);
        }
        // Read the start of the page only, stopping after the head.
        let mut stream = response.stream()?;
        let mut page: Vec<u8> = Vec::new();
        while let Some(chunk) = stream.next().await {
            page.extend_from_slice(&chunk?);
            let head_done = page
                .windows(7)
                .any(|window| window.eq_ignore_ascii_case(b"</head>"));
            if head_done || page.len() >= MAX_PAGE_BYTES {
                break;
            }
        }
        page.truncate(MAX_PAGE_BYTES);
        let html = String::from_utf8_lossy(&page);
        Ok(parse_html(url, &html))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_public_web_links() {
        assert!(allowed_url("https://www.rust-lang.org/learn"));
        assert!(allowed_url("http://example.com:8080/x?y=1#z"));
        assert!(allowed_url("https://user@example.com/"));
        assert!(!allowed_url("ftp://example.com"));
        assert!(!allowed_url("https://localhost/admin"));
        assert!(!allowed_url("https://printer.local/"));
        assert!(!allowed_url("https://intranet/"));
        assert!(!allowed_url("http://127.0.0.1:8000"));
        assert!(!allowed_url("http://192.168.1.1/"));
        assert!(!allowed_url("http://10.0.0.8/"));
        assert!(!allowed_url("http://100.64.1.1/"));
        assert!(!allowed_url("http://[::1]/"));
        assert!(!allowed_url("http://[fd00::1]/"));
        assert!(allowed_url("http://[2606:4700::1111]/"));
        assert!(!allowed_url(&format!(
            "https://example.com/{}",
            "a".repeat(3000)
        )));
    }

    #[test]
    fn reads_open_graph_tags() {
        let html = r#"<!doctype html><html><head>
            <meta charset="utf-8">
            <title>Fallback title</title>
            <meta property="og:title" content="Rust &amp; WebAssembly">
            <meta property='og:description' content='Fast, reliable, productive &#8212; pick three.'>
            <meta property="og:site_name" content="Rust">
            <meta property="og:image" content="https://www.rust-lang.org/logo.png">
            </head><body><meta property="og:title" content="ignored"></body></html>"#;
        let preview = parse_html("https://www.rust-lang.org", html).unwrap();
        assert_eq!(preview.title, "Rust & WebAssembly");
        assert_eq!(
            preview.description,
            "Fast, reliable, productive — pick three."
        );
        assert_eq!(preview.site, "Rust");
        assert_eq!(preview.image, "https://www.rust-lang.org/logo.png");
    }

    #[test]
    fn falls_back_to_title_and_description() {
        let html = "<HEAD><TITLE>\n  Plain   page \n</TITLE><META NAME=description CONTENT=\"About us\"></HEAD>";
        let preview = parse_html("https://example.com", html).unwrap();
        assert_eq!(preview.title, "Plain page");
        assert_eq!(preview.description, "About us");
        assert!(preview.image.is_empty());
    }

    #[test]
    fn gives_nothing_without_a_title() {
        assert!(parse_html("https://example.com", "<head><meta name=x></head>").is_none());
    }

    #[test]
    fn drops_insecure_images_and_long_text() {
        let html = format!(
            "<head><meta property=og:title content=\"{}\"><meta property=og:image content=\"http://x.test/i.png\"></head>",
            "word ".repeat(100)
        );
        let preview = parse_html("https://example.com", &html).unwrap();
        assert!(preview.title.chars().count() <= MAX_TITLE_CHARS + 1);
        assert!(preview.title.ends_with('…'));
        assert!(preview.image.is_empty());
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(
            decode_entities("a &lt;b&gt; &quot;c&quot; &#x27;d&#39; &amp;&amp; & e &bogus;"),
            "a <b> \"c\" 'd' && & e &bogus;"
        );
    }

    #[test]
    fn ignores_similar_tag_names() {
        assert_eq!(
            tags("<metadata x><meta a=1><meta/>", "meta"),
            vec!["meta a=1", "meta/"]
        );
        assert_eq!(
            attribute("meta data-content=\"no\" content=\"yes\"", "content").as_deref(),
            Some("yes")
        );
    }
}
