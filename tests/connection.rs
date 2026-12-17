//! Drives the real connection task against a scripted local server.

use std::sync::Arc;
use std::time::Duration;

use chat_app::NetworkId;
use chat_app::irc::Message;
use chat_app::net::{
    ChannelJoin, ConnectionConfig, NetEvent, ReconnectPolicy, Refusal, Registration, Sasl,
    ServerAddress, spawn,
};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines, ReadHalf, WriteHalf,
};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;
use tokio_rustls::rustls;

const WAIT: Duration = Duration::from_secs(10);

type Events = UnboundedReceiver<(NetworkId, NetEvent)>;

/// The server end of one connection.
struct FakeServer<S> {
    lines: Lines<BufReader<ReadHalf<S>>>,
    writer: WriteHalf<S>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> FakeServer<S> {
    fn new(stream: S) -> Self {
        let (reader, writer) = tokio::io::split(stream);
        Self {
            lines: BufReader::new(reader).lines(),
            writer,
        }
    }

    async fn expect(&mut self, wanted: &str) {
        let line = timeout(WAIT, self.lines.next_line())
            .await
            .expect("timed out waiting for the client")
            .expect("could not read from the client")
            .expect("the client closed the connection");
        assert_eq!(line, wanted);
    }

    async fn send(&mut self, line: &str) {
        self.writer
            .write_all(format!("{line}\r\n").as_bytes())
            .await
            .expect("could not write to the client");
    }
}

fn config(host: &str, port: u16, tls: bool, accept_invalid_certs: bool) -> ConnectionConfig {
    ConnectionConfig {
        address: ServerAddress {
            host: host.into(),
            port,
            tls,
            accept_invalid_certs,
            websocket: None,
        },
        registration: Registration {
            nick: "tester".into(),
            username: "tester".into(),
            realname: "Test User".into(),
            password: None,
            sasl: None,
            channels: vec![ChannelJoin::parse("#test").unwrap()],
        },
        reconnect: ReconnectPolicy {
            initial: Duration::from_millis(50),
            max: Duration::from_millis(100),
        },
        quit_message: "Testing".into(),
        websocket_keepalive: Duration::from_secs(25),
    }
}

async fn listen() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

async fn wait_for(events: &mut Events, wanted: impl Fn(&NetEvent) -> bool) -> NetEvent {
    loop {
        let (_, event) = timeout(WAIT, events.recv())
            .await
            .expect("timed out waiting for an event")
            .expect("the event channel closed");
        if wanted(&event) {
            return event;
        }
    }
}

fn is_final(event: &NetEvent) -> bool {
    event.is_final()
}

/// Opens a connection without capabilities, up to the point where the
/// server decides whether to let the client in.
async fn registering(listener: &TcpListener, password: bool) -> FakeServer<tokio::net::TcpStream> {
    let (stream, _) = listener.accept().await.unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    if password {
        server.expect("PASS wrong").await;
    }
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server
        .send(":irc.test 421 tester CAP :Unknown command")
        .await;
    server
}

/// The connection task ends after a refusal, without trying again.
async fn stops_after(
    refusal: Refusal,
    listener: &TcpListener,
    events: &mut Events,
    task: tokio::task::JoinHandle<()>,
) {
    let event = wait_for(events, |event| {
        matches!(event, NetEvent::Refused(_) | NetEvent::Disconnected { .. })
    })
    .await;
    assert_eq!(event, NetEvent::Refused(refusal));
    timeout(WAIT, task).await.unwrap().unwrap();
    // The back-off is 50 ms in these tests: nothing comes back.
    let again = timeout(Duration::from_millis(400), listener.accept()).await;
    assert!(again.is_err(), "the client connected again");
}

#[tokio::test]
async fn registers_joins_answers_pings_and_quits() {
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let (handle, task) = spawn(
        &tokio::runtime::Handle::current(),
        7,
        config("127.0.0.1", port, false, false),
        events_tx,
    );
    let (stream, _) = listener.accept().await.unwrap();
    let mut server = FakeServer::new(stream);

    server.expect("CAP LS 302").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server
        .send(":irc.test CAP * LS :multi-prefix server-time unknown-cap")
        .await;
    server.expect("CAP REQ :multi-prefix server-time").await;
    server
        .send(":irc.test CAP tester ACK :multi-prefix server-time")
        .await;
    server.expect("CAP END").await;
    server
        .send(":irc.test 433 * tester :Nickname is already in use")
        .await;
    server.expect("NICK tester_").await;
    server
        .send(":irc.test 001 tester_ :Welcome to the test network")
        .await;
    server.expect("JOIN #test").await;
    server.send("PING :token123").await;
    server.expect("PONG token123").await;

    let registered = wait_for(&mut events, |event| {
        matches!(event, NetEvent::Registered { .. })
    })
    .await;
    assert_eq!(
        registered,
        NetEvent::Registered {
            nick: "tester_".into()
        }
    );
    let welcome = wait_for(
        &mut events,
        |event| matches!(event, NetEvent::Message(msg) if msg.command == "001"),
    )
    .await;
    let NetEvent::Message(welcome) = welcome else {
        unreachable!()
    };
    assert_eq!(welcome.source_nick(), Some("irc.test"));

    assert!(handle.send(Message::privmsg("#test", "hello world")));
    server.expect("PRIVMSG #test :hello world").await;

    handle.quit(Some("Bye now".into()));
    server.expect("QUIT :Bye now").await;
    drop(server);
    timeout(WAIT, task).await.unwrap().unwrap();
    wait_for(&mut events, is_final).await;
    assert!(handle.is_closed());
}

#[tokio::test]
async fn reconnects_and_rejoins_channels() {
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let (handle, task) = spawn(
        &tokio::runtime::Handle::current(),
        1,
        config("127.0.0.1", port, false, false),
        events_tx,
    );

    // A server without capability support.
    let (stream, _) = listener.accept().await.unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server
        .send(":irc.test 421 tester CAP :Unknown command")
        .await;
    server.send(":irc.test 001 tester :Welcome").await;
    server.expect("JOIN #test").await;
    server.send(":tester!t@test JOIN #test").await;
    server.send(":tester!t@test JOIN #more").await;
    server.send("ERROR :Closing link (testing)").await;
    // Make sure both JOINs were read before the connection drops.
    wait_for(
        &mut events,
        |event| matches!(event, NetEvent::Message(msg) if msg.command == "ERROR"),
    )
    .await;
    drop(server);

    let lost = wait_for(&mut events, |event| {
        matches!(event, NetEvent::Disconnected { .. })
    })
    .await;
    let NetEvent::Disconnected {
        reason,
        reconnect_in,
    } = lost
    else {
        unreachable!()
    };
    assert_eq!(
        reason,
        "Server closed the connection: Closing link (testing)"
    );
    assert_eq!(reconnect_in, Some(Duration::from_millis(50)));

    let (stream, _) = listener.accept().await.unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server.send(":irc.test 001 tester :Welcome back").await;
    server.expect("JOIN #test,#more").await;

    handle.quit(None);
    server.expect("QUIT Testing").await;
    drop(server);
    timeout(WAIT, task).await.unwrap().unwrap();
}

#[tokio::test]
async fn logs_in_with_sasl() {
    let (listener, port) = listen().await;
    let (events_tx, _events) = unbounded_channel();
    let mut settings = config("127.0.0.1", port, false, false);
    settings.registration.sasl = Some(Sasl {
        account: "tester".into(),
        password: "s3cret".into(),
    });
    settings.registration.password = Some("serverpass".into());
    let (handle, task) = spawn(&tokio::runtime::Handle::current(), 2, settings, events_tx);

    let (stream, _) = listener.accept().await.unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    server.expect("PASS serverpass").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server.send(":irc.test CAP * LS * :multi-prefix").await;
    server.send(":irc.test CAP * LS :sasl=PLAIN,EXTERNAL").await;
    server.expect("CAP REQ :multi-prefix sasl").await;
    server
        .send(":irc.test CAP tester ACK :multi-prefix sasl")
        .await;
    server.expect("AUTHENTICATE PLAIN").await;
    server.send("AUTHENTICATE +").await;
    server
        .expect("AUTHENTICATE dGVzdGVyAHRlc3RlcgBzM2NyZXQ=")
        .await;
    server
        .send(":irc.test 900 tester tester!t@test tester :You are now logged in as tester")
        .await;
    server
        .send(":irc.test 903 tester :SASL authentication successful")
        .await;
    server.expect("CAP END").await;

    handle.quit(None);
    server.expect("QUIT Testing").await;
    drop(server);
    timeout(WAIT, task).await.unwrap().unwrap();
}

#[tokio::test]
async fn disconnect_works_while_still_connecting() {
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    // TLS to a server that never answers the handshake.
    let (handle, task) = spawn(
        &tokio::runtime::Handle::current(),
        3,
        config("127.0.0.1", port, true, false),
        events_tx,
    );
    let (_stream, _) = listener.accept().await.unwrap();
    handle.quit(None);
    timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
    wait_for(&mut events, is_final).await;
}

fn tls_acceptor() -> tokio_rustls::TlsAcceptor {
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(certified.signing_key.serialize_der().into());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let server_config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certified.cert.der().clone()], key)
        .unwrap();
    tokio_rustls::TlsAcceptor::from(Arc::new(server_config))
}

#[tokio::test]
async fn refuses_unknown_certificates_by_default() {
    let acceptor = tls_acceptor();
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let (handle, task) = spawn(
        &tokio::runtime::Handle::current(),
        4,
        config("localhost", port, true, false),
        events_tx,
    );
    let (stream, _) = listener.accept().await.unwrap();
    assert!(acceptor.accept(stream).await.is_err());

    let lost = wait_for(&mut events, |event| {
        matches!(event, NetEvent::Disconnected { .. })
    })
    .await;
    let NetEvent::Disconnected {
        reason,
        reconnect_in,
    } = lost
    else {
        unreachable!()
    };
    assert!(
        reason.contains("certificate"),
        "unexpected reason: {reason}"
    );
    assert!(reason.contains("Accept invalid certificates"));
    assert!(reconnect_in.is_some());

    handle.quit(None);
    timeout(WAIT, task).await.unwrap().unwrap();
}

#[tokio::test]
async fn accepts_self_signed_certificates_when_allowed() {
    let acceptor = tls_acceptor();
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let (handle, task) = spawn(
        &tokio::runtime::Handle::current(),
        5,
        config("localhost", port, true, true),
        events_tx,
    );
    let (stream, _) = listener.accept().await.unwrap();
    let stream = acceptor.accept(stream).await.unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    let connected = wait_for(&mut events, |event| {
        matches!(event, NetEvent::Connected { .. })
    })
    .await;
    assert!(matches!(connected, NetEvent::Connected { tls: true, .. }));

    handle.quit(None);
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server.expect("QUIT Testing").await;
    drop(server);
    timeout(WAIT, task).await.unwrap().unwrap();
}

/// The server end of a WebSocket connection: one IRC line per message.
struct FakeWebSocketServer {
    socket: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
}

impl FakeWebSocketServer {
    async fn expect(&mut self, wanted: &str) {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::Message as Frame;
        loop {
            let frame = timeout(WAIT, self.socket.next())
                .await
                .expect("timed out waiting for the client")
                .expect("the client closed the connection")
                .expect("could not read from the client");
            match frame {
                Frame::Text(text) => {
                    assert_eq!(text.as_str(), wanted);
                    return;
                }
                Frame::Ping(_) | Frame::Pong(_) => continue,
                other => panic!("unexpected frame {other:?}"),
            }
        }
    }

    async fn send(&mut self, line: &str) {
        use futures_util::SinkExt;
        use tokio_tungstenite::tungstenite::Message as Frame;
        self.socket
            .send(Frame::text(line))
            .await
            .expect("could not write to the client");
    }
}

#[tokio::test]
async fn speaks_irc_over_websocket() {
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let mut settings = config("127.0.0.1", port, false, false);
    settings.address.websocket = Some("/irc".into());
    let (handle, task) = spawn(&tokio::runtime::Handle::current(), 11, settings, events_tx);
    let connecting = wait_for(&mut events, |e| matches!(e, NetEvent::Connecting { .. })).await;
    assert_eq!(
        connecting,
        NetEvent::Connecting {
            address: format!("ws://127.0.0.1:{port}/irc"),
            attempt: 1
        }
    );
    let (stream, _) = listener.accept().await.unwrap();
    let socket =
        tokio_tungstenite::accept_hdr_async(stream, |request: &Request, mut response: Response| {
            assert_eq!(request.uri().path(), "/irc");
            let offered = request.headers().get("Sec-WebSocket-Protocol").unwrap();
            assert_eq!(offered, "text.ircv3.net, binary.ircv3.net");
            response
                .headers_mut()
                .insert("Sec-WebSocket-Protocol", "text.ircv3.net".parse().unwrap());
            Ok(response)
        })
        .await
        .unwrap();
    let mut server = FakeWebSocketServer { socket };

    server.expect("CAP LS 302").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server.send(":irc.test CAP * LS :server-time").await;
    server.expect("CAP REQ server-time").await;
    server.send(":irc.test CAP tester ACK :server-time").await;
    server.expect("CAP END").await;
    server.send(":irc.test 001 tester :Welcome").await;
    server.expect("JOIN #test").await;
    wait_for(&mut events, |e| matches!(e, NetEvent::Registered { .. })).await;

    // Several lines in one message are tolerated.
    server.send("PING :one\r\nPING :two").await;
    server.expect("PONG one").await;
    server.expect("PONG two").await;

    assert!(handle.send(Message::privmsg("#test", "hello over websocket")));
    server.expect("PRIVMSG #test :hello over websocket").await;

    handle.quit(None);
    server.expect("QUIT Testing").await;
    drop(server);
    timeout(WAIT, task).await.unwrap().unwrap();
    wait_for(&mut events, is_final).await;
}

#[tokio::test]
async fn reports_refused_websocket_connections() {
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let mut settings = config("127.0.0.1", port, false, false);
    settings.address.websocket = Some("/irc".into());
    let (handle, _task) = spawn(&tokio::runtime::Handle::current(), 12, settings, events_tx);
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut request = vec![0u8; 2048];
    let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut request).await;
    stream
        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
        .await
        .unwrap();
    let lost = wait_for(&mut events, |e| matches!(e, NetEvent::Disconnected { .. })).await;
    let NetEvent::Disconnected { reason, .. } = lost else {
        unreachable!()
    };
    assert!(reason.contains("HTTP 404"), "{reason}");
    handle.quit(None);
}

#[tokio::test]
async fn keeps_quiet_websocket_connections_alive() {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message as Frame;

    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let mut settings = config("127.0.0.1", port, false, false);
    settings.address.websocket = Some("/irc".into());
    settings.websocket_keepalive = Duration::from_millis(300);
    let (handle, _task) = spawn(&tokio::runtime::Handle::current(), 13, settings, events_tx);
    let (stream, _) = listener.accept().await.unwrap();
    let socket = tokio_tungstenite::accept_hdr_async(
        stream,
        |_: &tokio_tungstenite::tungstenite::handshake::server::Request,
         mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
            response
                .headers_mut()
                .insert("Sec-WebSocket-Protocol", "text.ircv3.net".parse().unwrap());
            Ok(response)
        },
    )
    .await
    .unwrap();
    let mut server = FakeWebSocketServer { socket };
    server.expect("CAP LS 302").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server.send(":irc.test 001 tester :Welcome").await;
    server.expect("JOIN #test").await;
    wait_for(&mut events, |e| matches!(e, NetEvent::Registered { .. })).await;
    // With nothing to say, the client pings at the WebSocket level.
    let frame = timeout(WAIT, server.socket.next())
        .await
        .expect("no keep-alive ping")
        .unwrap()
        .unwrap();
    assert!(matches!(frame, Frame::Ping(_)), "{frame:?}");
    handle.quit(None);
}

#[tokio::test]
async fn stops_when_the_network_wants_an_account() {
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let (_handle, task) = spawn(
        &tokio::runtime::Handle::current(),
        10,
        config("127.0.0.1", port, false, false),
        events_tx,
    );
    let mut server = registering(&listener, false).await;
    server
        .send("FAIL * ACCOUNT_REQUIRED :This network is for members.")
        .await;
    server
        .send("ERROR :Closing Link: host (Members only)")
        .await;
    drop(server);
    stops_after(Refusal::AccountRequired, &listener, &mut events, task).await;
}

#[tokio::test]
async fn stops_when_the_account_login_fails() {
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let mut settings = config("127.0.0.1", port, false, false);
    settings.registration.sasl = Some(Sasl {
        account: "tester".into(),
        password: "wrong".into(),
    });
    let (_handle, task) = spawn(&tokio::runtime::Handle::current(), 11, settings, events_tx);

    let (stream, _) = listener.accept().await.unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server.send(":irc.test CAP * LS :sasl").await;
    server.expect("CAP REQ sasl").await;
    server.send(":irc.test CAP tester ACK :sasl").await;
    server.expect("AUTHENTICATE PLAIN").await;
    server.send("AUTHENTICATE +").await;
    server
        .expect("AUTHENTICATE dGVzdGVyAHRlc3RlcgB3cm9uZw==")
        .await;
    server
        .send(":irc.test 904 tester :SASL authentication failed")
        .await;
    server.expect("CAP END").await;
    server
        .send("FAIL * ACCOUNT_REQUIRED :This network is for members.")
        .await;
    server
        .send("ERROR :Closing Link: host (Members only)")
        .await;
    drop(server);
    stops_after(Refusal::LoginFailed, &listener, &mut events, task).await;
}

#[tokio::test]
async fn stops_when_the_server_password_is_wrong() {
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let mut settings = config("127.0.0.1", port, false, false);
    settings.registration.password = Some("wrong".into());
    let (_handle, task) = spawn(&tokio::runtime::Handle::current(), 12, settings, events_tx);
    let mut server = registering(&listener, true).await;
    server
        .send(":irc.test 464 tester :Password incorrect")
        .await;
    server
        .send("ERROR :Closing Link: host (Bad password)")
        .await;
    drop(server);
    stops_after(Refusal::PasswordIncorrect, &listener, &mut events, task).await;
}

#[tokio::test]
async fn keeps_reconnecting_where_a_failed_login_still_gets_in() {
    // Like most public networks: a failed account login is reported, and
    // the connection carries on without the account.
    let (listener, port) = listen().await;
    let (events_tx, mut events) = unbounded_channel();
    let mut settings = config("127.0.0.1", port, false, false);
    settings.registration.sasl = Some(Sasl {
        account: "tester".into(),
        password: "wrong".into(),
    });
    let (handle, task) = spawn(&tokio::runtime::Handle::current(), 13, settings, events_tx);

    let (stream, _) = listener.accept().await.unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    server.expect("NICK tester").await;
    server.expect("USER tester 0 * :Test User").await;
    server.send(":irc.test CAP * LS :sasl").await;
    server.expect("CAP REQ sasl").await;
    server.send(":irc.test CAP tester ACK :sasl").await;
    server.expect("AUTHENTICATE PLAIN").await;
    server.send("AUTHENTICATE +").await;
    server
        .expect("AUTHENTICATE dGVzdGVyAHRlc3RlcgB3cm9uZw==")
        .await;
    server
        .send(":irc.test 904 tester :SASL authentication failed")
        .await;
    server.expect("CAP END").await;
    server.send(":irc.test 001 tester :Welcome").await;
    server.expect("JOIN #test").await;
    server.send("ERROR :Closing Link: host (Restarting)").await;
    drop(server);

    let lost = wait_for(&mut events, |event| {
        matches!(event, NetEvent::Refused(_) | NetEvent::Disconnected { .. })
    })
    .await;
    assert_eq!(
        lost,
        NetEvent::Disconnected {
            reason: "Server closed the connection: Closing Link: host (Restarting)".into(),
            reconnect_in: Some(Duration::from_millis(50)),
        }
    );
    let (stream, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
    let mut server = FakeServer::new(stream);
    server.expect("CAP LS 302").await;
    handle.quit(None);
    drop(server);
    timeout(WAIT, task).await.unwrap().unwrap();
}
