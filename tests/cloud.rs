//! Runs the cloud client against a scripted local HTTP server.

use chat_app::cloud::{CloudClient, CloudLine};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn listen() -> (TcpListener, CloudClient) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!(
        "http://127.0.0.1:{}/",
        listener.local_addr().unwrap().port()
    );
    let client = CloudClient::new(&address, "cat_test_token").unwrap();
    (listener, client)
}

/// Answers one request with `status` and `body`; returns the request it got.
async fn serve_once(listener: &TcpListener, status: &str, body: &str) -> String {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut request = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = socket.read(&mut chunk).await.unwrap();
        request.extend_from_slice(&chunk[..read]);
        if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .map_or(0, |value| value.trim().parse::<usize>().unwrap());
            if request.len() >= end + 4 + length {
                break;
            }
        }
        if read == 0 {
            break;
        }
    }
    let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(response.as_bytes()).await.unwrap();
    let _ = socket.shutdown().await;
    String::from_utf8_lossy(&request).into_owned()
}

fn lines() -> Vec<CloudLine> {
    vec![CloudLine {
        time: "12:00".into(),
        nick: "ferris".into(),
        text: "async closures are here".into(),
    }]
}

#[tokio::test]
async fn sends_summaries_with_the_device_token() {
    let (listener, client) = listen().await;
    let lines = lines();
    let (request, summary) = tokio::join!(
        serve_once(
            &listener,
            "200 OK",
            r#"{"summary":"- ferris: async closures"}"#
        ),
        client.summarize("#rust", &lines, "bob", "English"),
    );
    assert_eq!(summary.unwrap(), "- ferris: async closures");
    assert!(request.starts_with("POST /v1/summarize HTTP/1.1"));
    let lower = request.to_ascii_lowercase();
    assert!(lower.contains("authorization: bearer cat_test_token"));
    let body: serde_json::Value =
        serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["conversation"], "#rust");
    assert_eq!(body["nick"], "bob");
    assert_eq!(body["lines"][0]["text"], "async closures are here");
}

#[tokio::test]
async fn translates_and_asks() {
    let (listener, client) = listen().await;
    let (request, translation) = tokio::join!(
        serve_once(&listener, "200 OK", r#"{"translation":"Good morning"}"#),
        client.translate("Dobro jutro", "English"),
    );
    assert_eq!(translation.unwrap(), "Good morning");
    assert!(request.starts_with("POST /v1/translate "));

    let (_, answer) = tokio::join!(
        serve_once(
            &listener,
            "200 OK",
            r#"{"answer":"IRC is a chat protocol."}"#
        ),
        client.ask("what is IRC?", "#rust", &[], "bob"),
    );
    assert_eq!(answer.unwrap(), "IRC is a chat protocol.");
}

#[tokio::test]
async fn reports_the_service_errors() {
    let (listener, client) = listen().await;
    let (_, result) = tokio::join!(
        serve_once(
            &listener,
            "429 Too Many Requests",
            r#"{"error":"Too many requests. Wait a minute and try again."}"#
        ),
        client.translate("hi", "German"),
    );
    assert_eq!(
        result.unwrap_err().0,
        "Too many requests. Wait a minute and try again."
    );

    let (_, result) = tokio::join!(serve_once(&listener, "401 Unauthorized", ""), client.me());
    assert!(result.unwrap_err().0.contains("device token"));

    let (_, result) = tokio::join!(
        serve_once(&listener, "200 OK", r#"{"other":1}"#),
        client.me()
    );
    assert!(result.unwrap_err().0.contains("unexpected"));
}

#[tokio::test]
async fn reads_previews_and_their_absence() {
    let (listener, client) = listen().await;
    let (request, preview) = tokio::join!(
        serve_once(
            &listener,
            "200 OK",
            r#"{"url":"https://www.rust-lang.org/","title":"Rust","description":"Reliable software","site":"","image":""}"#
        ),
        client.preview("https://www.rust-lang.org/?a=1&b=2"),
    );
    let preview = preview.unwrap().unwrap();
    assert_eq!(preview.title, "Rust");
    assert!(
        request
            .starts_with("GET /v1/preview?url=https%3A%2F%2Fwww.rust-lang.org%2F%3Fa%3D1%26b%3D2 ")
    );

    let (_, nothing) = tokio::join!(
        serve_once(&listener, "204 No Content", ""),
        client.preview("https://example.com")
    );
    assert_eq!(nothing.unwrap(), None);
}

#[tokio::test]
async fn tells_when_nothing_answers() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    drop(listener);
    let client = CloudClient::new(&address, "cat_x").unwrap();
    assert!(client.me().await.unwrap_err().0.contains("Can't reach"));
}
