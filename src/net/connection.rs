//! The connection task: TCP, TLS and WebSocket transports, line framing,
//! flood control, keep-alive and reconnecting with back-off.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior, sleep, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::http::header::{HeaderValue, SEC_WEBSOCKET_PROTOCOL};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message as Frame};

use super::session::{Registration, Session};
use super::tls;
use crate::NetworkId;
use crate::irc::Message;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const QUIT_TIMEOUT: Duration = Duration::from_secs(2);
/// On WebSocket connections, send a WebSocket ping after this long without
/// sending anything. Some networks drop connections that are quiet for a
/// minute; the server's platform answers these pings itself, at no cost.
pub const WEBSOCKET_KEEPALIVE: Duration = Duration::from_secs(25);
/// Send our own PING after this much silence from the server...
const IDLE_PING: Duration = Duration::from_secs(90);
/// ...and give up on the connection if nothing arrives this long after it.
const PING_TIMEOUT: Duration = Duration::from_secs(60);
/// A connection that lasted this long resets the reconnect back-off.
const STABLE_CONNECTION: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_millis(250);
/// Longest line accepted from the server (IRCv3 tags included).
const MAX_LINE: usize = 16 * 1024;
/// Flood control: this many messages may go out at once...
const BURST: f64 = 5.0;
/// ...and then one more per second.
const REFILL_PER_SECOND: f64 = 1.0;

/// WebSocket subprotocols for IRC, in order of preference.
const WEBSOCKET_PROTOCOLS: &str = "text.ircv3.net, binary.ircv3.net";

/// Where to connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAddress {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub accept_invalid_certs: bool,
    /// For IRC over WebSocket, the path to open on the server, like `/irc`.
    pub websocket: Option<String>,
}

impl ServerAddress {
    /// Reads a WebSocket address: `wss://host[:port][/path]`, or `ws://…`
    /// without encryption.
    pub fn from_url(url: &str) -> Option<Self> {
        let url = url.trim();
        let (scheme, rest) = url.split_once("://")?;
        let tls = match scheme.to_ascii_lowercase().as_str() {
            "wss" => true,
            "ws" => false,
            _ => return None,
        };
        let (authority, path) = match rest.find(['/', '?', '#']) {
            Some(index) => rest.split_at(index),
            None => (rest, ""),
        };
        let path = path.split('#').next().unwrap_or_default();
        let path = match path {
            "" => "/".to_string(),
            query if query.starts_with('?') => format!("/{query}"),
            path => path.to_string(),
        };
        let default_port = if tls { 443 } else { 80 };
        let (host, port) = match authority.strip_prefix('[') {
            Some(bracketed) => {
                let (host, after) = bracketed.split_once(']')?;
                let port = match after.strip_prefix(':') {
                    Some(port) => port.parse().ok()?,
                    None if after.is_empty() => default_port,
                    None => return None,
                };
                (host, port)
            }
            None => match authority.split_once(':') {
                Some((host, port)) => (host, port.parse().ok()?),
                None => (authority, default_port),
            },
        };
        let usable = !host.is_empty()
            && port != 0
            && !authority.contains('@')
            && !url.contains(char::is_whitespace);
        usable.then(|| Self {
            host: host.to_string(),
            port,
            tls,
            accept_invalid_certs: false,
            websocket: Some(path),
        })
    }

    fn authority(&self, always_port: bool) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let default_port = match (&self.websocket, self.tls) {
            (Some(_), true) => 443,
            (Some(_), false) => 80,
            (None, _) => 0,
        };
        if always_port || self.port != default_port {
            format!("{host}:{}", self.port)
        } else {
            host
        }
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.websocket {
            Some(path) => {
                let scheme = if self.tls { "wss" } else { "ws" };
                write!(f, "{scheme}://{}{path}", self.authority(false))
            }
            None => f.write_str(&self.authority(true)),
        }
    }
}

/// How long to wait before reconnecting: `initial`, doubling up to `max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub initial: Duration,
    pub max: Duration,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(2),
            max: Duration::from_secs(60),
        }
    }
}

impl ReconnectPolicy {
    fn delay(&self, failures: u32) -> Duration {
        let factor = 1u32.checked_shl(failures.min(16)).unwrap_or(u32::MAX);
        self.initial.saturating_mul(factor).min(self.max)
    }
}

/// Everything a connection needs.
#[derive(Debug, Clone)]
pub struct ConnectionConfig {
    pub address: ServerAddress,
    pub registration: Registration,
    pub reconnect: ReconnectPolicy,
    pub quit_message: String,
    /// How often a quiet WebSocket connection sends a ping; normally
    /// `WEBSOCKET_KEEPALIVE`.
    pub websocket_keepalive: Duration,
}

/// Requests from the user interface to the connection.
#[derive(Debug)]
pub enum Command {
    Send(Message),
    Quit(Option<String>),
    Reconnect,
}

/// Why a server turned the login away. Trying again with the same settings
/// cannot help, so the connection stops until the user changes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Only people who log in to an account may use the network, and no
    /// account was given (`FAIL * ACCOUNT_REQUIRED`).
    AccountRequired,
    /// The account name or password was not accepted: SASL failed, and the
    /// server closed the connection.
    LoginFailed,
    /// The server password was not accepted (464).
    PasswordIncorrect,
}

/// What happens on the connection, reported to the user interface.
#[derive(Debug, Clone, PartialEq)]
pub enum NetEvent {
    Connecting {
        address: String,
        attempt: u32,
    },
    Connected {
        address: String,
        tls: bool,
    },
    Registered {
        nick: String,
    },
    Message(Message),
    /// The connection ended. With `reconnect_in` set, a new attempt follows
    /// after that delay; without it, the connection task has stopped.
    Disconnected {
        reason: String,
        reconnect_in: Option<Duration>,
    },
    /// The server turned the login away and closed the connection. The
    /// connection task has stopped.
    Refused(Refusal),
}

impl NetEvent {
    /// Whether the connection task stops after this event.
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Self::Disconnected {
                reconnect_in: None,
                ..
            } | Self::Refused(_)
        )
    }
}

/// Sends commands to a running connection.
#[derive(Debug, Clone)]
pub struct Handle {
    commands: mpsc::UnboundedSender<Command>,
}

impl Handle {
    pub fn send(&self, msg: Message) -> bool {
        self.commands.send(Command::Send(msg)).is_ok()
    }

    pub fn quit(&self, reason: Option<String>) {
        let _ = self.commands.send(Command::Quit(reason));
    }

    pub fn reconnect(&self) {
        let _ = self.commands.send(Command::Reconnect);
    }

    /// Whether the connection task has stopped.
    pub fn is_closed(&self) -> bool {
        self.commands.is_closed()
    }
}

/// Starts a connection task on `runtime`. Events arrive on `events`, tagged with `id`.
pub fn spawn(
    runtime: &tokio::runtime::Handle,
    id: NetworkId,
    config: ConnectionConfig,
    events: mpsc::UnboundedSender<(NetworkId, NetEvent)>,
) -> (Handle, JoinHandle<()>) {
    let (commands, receiver) = mpsc::unbounded_channel();
    let task = runtime.spawn(run(id, config, receiver, events));
    (Handle { commands }, task)
}

enum Outcome {
    /// The user asked to disconnect.
    Quit,
    /// The user asked to reconnect now.
    Reconnect,
    /// The connection failed or dropped.
    Lost(String),
    /// The server turned the login away.
    Refused(Refusal),
}

/// Watches messages that arrive before registration for signs that the
/// server is turning the login away.
#[derive(Debug, Default)]
struct LoginWatch {
    refusal: Option<Refusal>,
    sasl_failed: bool,
}

impl LoginWatch {
    fn note(&mut self, msg: &Message) {
        match msg.command.as_str() {
            "904" => self.sasl_failed = true,
            "464" => self.refusal = Some(Refusal::PasswordIncorrect),
            "FAIL" if msg.param(1) == Some("ACCOUNT_REQUIRED") => {
                self.refusal = Some(if self.sasl_failed {
                    Refusal::LoginFailed
                } else {
                    Refusal::AccountRequired
                });
            }
            _ => {}
        }
    }

    /// How a connection the server ended turns out: refused when the server
    /// turned the login away before letting us in, otherwise lost, with the
    /// server's own reason when it gave one.
    fn outcome(&self, registered: bool, server_error: Option<String>, fallback: String) -> Outcome {
        let refusal = self
            .refusal
            .or(self.sasl_failed.then_some(Refusal::LoginFailed));
        match refusal {
            Some(refusal) if !registered => Outcome::Refused(refusal),
            _ => Outcome::Lost(server_error.unwrap_or(fallback)),
        }
    }
}

async fn run(
    id: NetworkId,
    config: ConnectionConfig,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<(NetworkId, NetEvent)>,
) {
    let emit = |event: NetEvent| {
        let _ = events.send((id, event));
    };
    let address = config.address.to_string();
    let mut session = Session::new(config.registration.clone());
    let mut failures: u32 = 0;

    loop {
        emit(NetEvent::Connecting {
            address: address.clone(),
            attempt: failures + 1,
        });
        // Stay responsive while connecting: a slow server must not delay "Disconnect".
        let attempt = timeout(CONNECT_TIMEOUT, connect(&config.address));
        tokio::pin!(attempt);
        let result = loop {
            tokio::select! {
                result = &mut attempt => break result,
                command = commands.recv() => match command {
                    None | Some(Command::Quit(_)) => {
                        emit(NetEvent::Disconnected {
                            reason: "Disconnected".into(),
                            reconnect_in: None,
                        });
                        return;
                    }
                    Some(Command::Reconnect | Command::Send(_)) => {}
                },
            }
        };
        let outcome = match result {
            Err(_) => Outcome::Lost("Connection timed out".into()),
            Ok(Err(err)) => Outcome::Lost(describe_connect_error(&err)),
            Ok(Ok(stream)) => {
                emit(NetEvent::Connected {
                    address: address.clone(),
                    tls: config.address.tls,
                });
                let started = Instant::now();
                let outcome = drive(stream, &mut session, &mut commands, &emit, &config).await;
                if started.elapsed() >= STABLE_CONNECTION {
                    failures = 0;
                }
                outcome
            }
        };

        let reason = match outcome {
            Outcome::Quit => {
                emit(NetEvent::Disconnected {
                    reason: "Disconnected".into(),
                    reconnect_in: None,
                });
                return;
            }
            Outcome::Reconnect => {
                failures = 0;
                emit(NetEvent::Disconnected {
                    reason: "Reconnecting".into(),
                    reconnect_in: Some(Duration::ZERO),
                });
                continue;
            }
            Outcome::Lost(reason) => reason,
            Outcome::Refused(refusal) => {
                emit(NetEvent::Refused(refusal));
                return;
            }
        };

        let delay = config.reconnect.delay(failures);
        failures = failures.saturating_add(1);
        emit(NetEvent::Disconnected {
            reason,
            reconnect_in: Some(delay),
        });

        let wait = sleep(delay);
        tokio::pin!(wait);
        loop {
            tokio::select! {
                () = &mut wait => break,
                command = commands.recv() => match command {
                    None | Some(Command::Quit(_)) => {
                        emit(NetEvent::Disconnected {
                            reason: "Disconnected".into(),
                            reconnect_in: None,
                        });
                        return;
                    }
                    Some(Command::Reconnect) => {
                        failures = 0;
                        break;
                    }
                    // Not connected; the interface tells the user.
                    Some(Command::Send(_)) => {}
                },
            }
        }
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// An open connection that carries IRC lines.
enum Link {
    /// TCP, with or without TLS: lines end in CR LF.
    Stream {
        reader: ReadHalf<Box<dyn Stream>>,
        writer: WriteHalf<Box<dyn Stream>>,
        inbox: LineBuffer,
        chunk: Vec<u8>,
    },
    /// IRC over WebSocket: one line per message.
    WebSocket {
        socket: Box<WebSocketStream<Box<dyn Stream>>>,
        binary: bool,
    },
}

/// What arrived on a link.
enum Received {
    Lines(Vec<String>),
    Closed,
    Overlong,
}

impl Link {
    fn stream(stream: Box<dyn Stream>) -> Self {
        let (reader, writer) = tokio::io::split(stream);
        Self::Stream {
            reader,
            writer,
            inbox: LineBuffer::default(),
            chunk: vec![0u8; 8192],
        }
    }

    /// Waits for the next lines. Safe to cancel: nothing received is lost.
    async fn receive(&mut self) -> io::Result<Received> {
        match self {
            Self::Stream {
                reader,
                inbox,
                chunk,
                ..
            } => loop {
                let mut lines = Vec::new();
                while let Some(line) = inbox.next_line() {
                    lines.push(line);
                }
                if !lines.is_empty() {
                    return Ok(Received::Lines(lines));
                }
                let count = reader.read(chunk).await?;
                if count == 0 {
                    return Ok(Received::Closed);
                }
                if !inbox.extend(&chunk[..count]) {
                    return Ok(Received::Overlong);
                }
            },
            Self::WebSocket { socket, .. } => loop {
                let text = match socket.next().await {
                    None | Some(Ok(Frame::Close(_))) => return Ok(Received::Closed),
                    Some(Err(tungstenite::Error::Capacity(_))) => return Ok(Received::Overlong),
                    Some(Err(err)) => return Err(websocket_error(err)),
                    Some(Ok(Frame::Text(text))) => text.as_str().to_string(),
                    Some(Ok(Frame::Binary(bytes))) => decode(&bytes),
                    // Pings are answered by the WebSocket layer itself.
                    Some(Ok(_)) => continue,
                };
                // One line per message, but tolerate servers that send several.
                let lines: Vec<String> = text
                    .split(['\r', '\n'])
                    .filter(|line| !line.is_empty())
                    .map(str::to_string)
                    .collect();
                if !lines.is_empty() {
                    return Ok(Received::Lines(lines));
                }
            },
        }
    }

    fn is_websocket(&self) -> bool {
        matches!(self, Self::WebSocket { .. })
    }

    /// Sends a WebSocket ping, which keeps quiet connections open.
    async fn keep_alive(&mut self) -> io::Result<()> {
        match self {
            Self::Stream { .. } => Ok(()),
            Self::WebSocket { socket, .. } => {
                with_timeout(async {
                    socket
                        .send(Frame::Ping(Default::default()))
                        .await
                        .map_err(websocket_error)
                })
                .await
            }
        }
    }

    /// Sends lines, without CR LF, and waits until they are on their way.
    async fn send(&mut self, lines: Vec<String>) -> io::Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        match self {
            Self::Stream { writer, .. } => {
                for line in lines {
                    with_timeout(writer.write_all(format!("{line}\r\n").as_bytes())).await?;
                }
                with_timeout(writer.flush()).await
            }
            Self::WebSocket { socket, binary } => {
                for line in lines {
                    let frame = if *binary {
                        Frame::binary(line.into_bytes())
                    } else {
                        Frame::text(line)
                    };
                    with_timeout(async { socket.feed(frame).await.map_err(websocket_error) })
                        .await?;
                }
                with_timeout(async { socket.flush().await.map_err(websocket_error) }).await
            }
        }
    }

    /// Sends QUIT and waits briefly for the server to close its side, so the
    /// message is delivered before the connection goes away.
    async fn quit(&mut self, reason: &str) {
        let line = Message::new("QUIT", &[reason]).to_wire();
        let _ = timeout(QUIT_TIMEOUT, async {
            self.send(vec![line]).await?;
            while let Ok(Received::Lines(_)) = self.receive().await {}
            Ok::<(), io::Error>(())
        })
        .await;
        match self {
            Self::Stream { writer, .. } => {
                let _ = timeout(QUIT_TIMEOUT, writer.shutdown()).await;
            }
            Self::WebSocket { socket, .. } => {
                let _ = timeout(QUIT_TIMEOUT, WebSocketStream::close(socket.as_mut(), None)).await;
            }
        }
    }
}

async fn connect(address: &ServerAddress) -> io::Result<Link> {
    let Some(path) = &address.websocket else {
        return Ok(Link::stream(open_stream(address).await?));
    };
    match websocket(open_stream(address).await?, address, path, true).await {
        // Some servers don't take part in subprotocol negotiation.
        Err(tungstenite::Error::Protocol(ProtocolError::SecWebSocketSubProtocolError(_))) => {
            websocket(open_stream(address).await?, address, path, false).await
        }
        result => result,
    }
    .map_err(websocket_error)
}

async fn websocket(
    stream: Box<dyn Stream>,
    address: &ServerAddress,
    path: &str,
    negotiate: bool,
) -> Result<Link, tungstenite::Error> {
    let scheme = if address.tls { "wss" } else { "ws" };
    let mut request =
        format!("{scheme}://{}{path}", address.authority(false)).into_client_request()?;
    if negotiate {
        request.headers_mut().insert(
            SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static(WEBSOCKET_PROTOCOLS),
        );
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_LINE))
        .max_frame_size(Some(MAX_LINE));
    let (socket, response) =
        tokio_tungstenite::client_async_with_config(request, stream, Some(config)).await?;
    let binary = response
        .headers()
        .get(SEC_WEBSOCKET_PROTOCOL)
        .is_some_and(|protocol| protocol.as_bytes() == b"binary.ircv3.net");
    Ok(Link::WebSocket {
        socket: Box::new(socket),
        binary,
    })
}

fn websocket_error(err: tungstenite::Error) -> io::Error {
    match err {
        tungstenite::Error::Io(err) => err,
        tungstenite::Error::Http(response) => io::Error::other(format!(
            "the server refused the WebSocket connection (HTTP {})",
            response.status().as_u16()
        )),
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            io::Error::new(io::ErrorKind::ConnectionReset, "the connection closed")
        }
        other => io::Error::other(other.to_string()),
    }
}

async fn open_stream(address: &ServerAddress) -> io::Result<Box<dyn Stream>> {
    let tcp = TcpStream::connect((address.host.as_str(), address.port)).await?;
    let _ = tcp.set_nodelay(true);
    if !address.tls {
        return Ok(Box::new(tcp));
    }
    let connector =
        tokio_rustls::TlsConnector::from(tls::client_config(address.accept_invalid_certs));
    let name = tokio_rustls::rustls::pki_types::ServerName::try_from(address.host.clone())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid server name"))?;
    let stream = connector.connect(name, tcp).await?;
    Ok(Box::new(stream))
}

fn describe_connect_error(err: &io::Error) -> String {
    let text = err.to_string();
    if text.contains("certificate") {
        format!(
            "TLS error: {text}. If this server uses a self-signed certificate, turn on \
             \"Accept invalid certificates\" in its settings."
        )
    } else {
        format!("Could not connect: {text}")
    }
}

async fn drive(
    mut link: Link,
    session: &mut Session,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    emit: &(impl Fn(NetEvent) + Sync),
    config: &ConnectionConfig,
) -> Outcome {
    let mut queue = SendQueue::new(Instant::now());
    for msg in session.start() {
        queue.push_urgent(msg);
    }
    let mut last_activity = Instant::now();
    let mut last_sent = Instant::now();
    let mut ping_sent: Option<Instant> = None;
    let mut server_error: Option<String> = None;
    let mut login = LoginWatch::default();
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        match flush(&mut link, &mut queue).await {
            Ok(true) => last_sent = Instant::now(),
            Ok(false) => {}
            Err(err) => {
                let fallback = format!("Connection lost: {err}");
                return login.outcome(session.is_registered(), server_error, fallback);
            }
        }
        tokio::select! {
            received = link.receive() => {
                let lines = match received {
                    Ok(Received::Lines(lines)) => lines,
                    Ok(Received::Closed) => {
                        let fallback = "Connection closed by the server".to_string();
                        return login.outcome(session.is_registered(), server_error, fallback);
                    }
                    Ok(Received::Overlong) => {
                        return Outcome::Lost("The server sent an overlong line".into());
                    }
                    Err(err) => {
                        let fallback = format!("Connection lost: {err}");
                        return login.outcome(session.is_registered(), server_error, fallback);
                    }
                };
                last_activity = Instant::now();
                ping_sent = None;
                for line in lines {
                    let Ok(msg) = Message::parse(&line) else {
                        continue;
                    };
                    log::trace!("<< {line}");
                    if msg.command == "ERROR" {
                        server_error = msg
                            .param(0)
                            .map(|reason| format!("Server closed the connection: {reason}"));
                    }
                    let registered = session.is_registered();
                    if !registered {
                        login.note(&msg);
                    }
                    let output = session.handle(&msg, std::time::Instant::now());
                    for reply in output.send {
                        // Protocol replies must not wait behind queued chat lines.
                        if !registered || reply.command == "PONG" {
                            queue.push_urgent(reply);
                        } else {
                            queue.push(reply);
                        }
                    }
                    if let Some(nick) = output.registered {
                        emit(NetEvent::Registered { nick });
                    }
                    emit(NetEvent::Message(msg));
                }
            }
            command = commands.recv() => match command {
                Some(Command::Send(msg)) => {
                    session.on_send(&msg);
                    queue.push(msg);
                }
                Some(Command::Quit(reason)) => {
                    let reason = reason.unwrap_or_else(|| config.quit_message.clone());
                    link.quit(&reason).await;
                    return Outcome::Quit;
                }
                Some(Command::Reconnect) => {
                    link.quit("Reconnecting").await;
                    return Outcome::Reconnect;
                }
                None => {
                    link.quit(&config.quit_message).await;
                    return Outcome::Quit;
                }
            },
            _ = ticker.tick() => {
                let now = Instant::now();
                if link.is_websocket()
                    && now.duration_since(last_sent) >= config.websocket_keepalive
                {
                    if let Err(err) = link.keep_alive().await {
                        let fallback = format!("Connection lost: {err}");
                        return login.outcome(session.is_registered(), server_error, fallback);
                    }
                    last_sent = now;
                }
                match ping_sent {
                    Some(sent) if now.duration_since(sent) >= PING_TIMEOUT => {
                        return Outcome::Lost("Ping timeout".into());
                    }
                    None if now.duration_since(last_activity) >= IDLE_PING => {
                        queue.push_urgent(Message::new("PING", &["keepalive"]));
                        ping_sent = Some(now);
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Sends what flood control allows; returns whether anything went out.
async fn flush(link: &mut Link, queue: &mut SendQueue) -> io::Result<bool> {
    let mut lines = Vec::new();
    while let Some(msg) = queue.pop(Instant::now()) {
        let line = msg.to_wire();
        log::trace!(">> {}", redact(&msg, &line));
        lines.push(line);
    }
    let sent = !lines.is_empty();
    link.send(lines).await?;
    Ok(sent)
}

async fn with_timeout(io: impl Future<Output = io::Result<()>>) -> io::Result<()> {
    timeout(WRITE_TIMEOUT, io)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the server stopped reading"))?
}

/// Hides passwords from debug logs.
fn redact(msg: &Message, line: &str) -> String {
    let secret = match msg.command.as_str() {
        "PASS" => true,
        "AUTHENTICATE" => !matches!(msg.param(0), Some("PLAIN" | "+")),
        "PRIVMSG" => msg
            .param(1)
            .is_some_and(|text| text.to_ascii_lowercase().starts_with("identify")),
        _ => false,
    };
    if secret {
        format!("{} <hidden>", msg.command)
    } else {
        line.to_string()
    }
}

/// Outgoing messages with flood control. Urgent messages (registration, PONG,
/// QUIT) skip the queue.
struct SendQueue {
    urgent: VecDeque<Message>,
    normal: VecDeque<Message>,
    tokens: f64,
    last: Instant,
}

impl SendQueue {
    fn new(now: Instant) -> Self {
        Self {
            urgent: VecDeque::new(),
            normal: VecDeque::new(),
            tokens: BURST,
            last: now,
        }
    }

    fn push(&mut self, msg: Message) {
        self.normal.push_back(msg);
    }

    fn push_urgent(&mut self, msg: Message) {
        self.urgent.push_back(msg);
    }

    fn pop(&mut self, now: Instant) -> Option<Message> {
        if let Some(msg) = self.urgent.pop_front() {
            return Some(msg);
        }
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * REFILL_PER_SECOND).min(BURST);
        if self.tokens >= 1.0 {
            let msg = self.normal.pop_front()?;
            self.tokens -= 1.0;
            return Some(msg);
        }
        None
    }
}

/// Collects bytes from the socket and hands out complete lines.
#[derive(Default)]
struct LineBuffer {
    data: Vec<u8>,
}

impl LineBuffer {
    /// Adds bytes; returns false when a line grows beyond the limit.
    fn extend(&mut self, bytes: &[u8]) -> bool {
        self.data.extend_from_slice(bytes);
        let pending = self
            .data
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(self.data.len(), |newline| self.data.len() - newline - 1);
        pending <= MAX_LINE
    }

    fn next_line(&mut self) -> Option<String> {
        let newline = self.data.iter().position(|&b| b == b'\n')?;
        let mut line: Vec<u8> = self.data.drain(..=newline).collect();
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        Some(decode(&line))
    }
}

/// UTF-8, with a Latin-1 fallback for servers and clients that still send it.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_and_decodes_latin1() {
        let mut buffer = LineBuffer::default();
        assert!(buffer.extend(b"PING :a\r\nPRIVMSG #x :caf\xe9\nPART"));
        assert_eq!(buffer.next_line().as_deref(), Some("PING :a"));
        assert_eq!(buffer.next_line().as_deref(), Some("PRIVMSG #x :café"));
        assert_eq!(buffer.next_line(), None);
        assert!(buffer.extend(b" #x\r\n"));
        assert_eq!(buffer.next_line().as_deref(), Some("PART #x"));
    }

    #[test]
    fn refuses_endless_lines() {
        let mut buffer = LineBuffer::default();
        assert!(!buffer.extend(&vec![b'a'; MAX_LINE + 1]));
    }

    #[test]
    fn throttles_after_a_burst() {
        let start = Instant::now();
        let mut queue = SendQueue::new(start);
        for i in 0..8 {
            queue.push(Message::new("PRIVMSG", &["#a", &i.to_string()]));
        }
        queue.push_urgent(Message::new("PONG", &["x"]));
        assert_eq!(queue.pop(start).unwrap().command, "PONG");
        for _ in 0..5 {
            assert!(queue.pop(start).is_some());
        }
        assert!(queue.pop(start).is_none());
        assert!(queue.pop(start + Duration::from_millis(1100)).is_some());
        assert!(queue.pop(start + Duration::from_millis(1200)).is_none());
    }

    #[test]
    fn backs_off_exponentially() {
        let policy = ReconnectPolicy::default();
        assert_eq!(policy.delay(0), Duration::from_secs(2));
        assert_eq!(policy.delay(1), Duration::from_secs(4));
        assert_eq!(policy.delay(4), Duration::from_secs(32));
        assert_eq!(policy.delay(5), Duration::from_secs(60));
        assert_eq!(policy.delay(100), Duration::from_secs(60));
    }

    #[test]
    fn hides_passwords_in_logs() {
        let pass = Message::new("PASS", &["secret"]);
        assert_eq!(redact(&pass, &pass.to_wire()), "PASS <hidden>");
        let auth = Message::new("AUTHENTICATE", &["c2VjcmV0"]);
        assert_eq!(redact(&auth, &auth.to_wire()), "AUTHENTICATE <hidden>");
        let identify = Message::privmsg("NickServ", "IDENTIFY secret");
        assert_eq!(redact(&identify, &identify.to_wire()), "PRIVMSG <hidden>");
        let plain = Message::new("AUTHENTICATE", &["PLAIN"]);
        assert_eq!(redact(&plain, &plain.to_wire()), "AUTHENTICATE PLAIN");
    }

    #[test]
    fn formats_addresses() {
        let address = ServerAddress {
            host: "irc.example.net".into(),
            port: 6697,
            tls: true,
            accept_invalid_certs: false,
            websocket: None,
        };
        assert_eq!(address.to_string(), "irc.example.net:6697");
        let v6 = ServerAddress {
            host: "::1".into(),
            ..address.clone()
        };
        assert_eq!(v6.to_string(), "[::1]:6697");
        let websocket = ServerAddress {
            port: 443,
            websocket: Some("/irc".into()),
            ..address
        };
        assert_eq!(websocket.to_string(), "wss://irc.example.net/irc");
    }

    #[test]
    fn reads_websocket_addresses() {
        let address = ServerAddress::from_url("wss://chat.example.org/irc").unwrap();
        assert_eq!(address.host, "chat.example.org");
        assert_eq!(address.port, 443);
        assert!(address.tls);
        assert_eq!(address.websocket.as_deref(), Some("/irc"));
        assert_eq!(address.to_string(), "wss://chat.example.org/irc");

        let local = ServerAddress::from_url(" WS://127.0.0.1:8080 ").unwrap();
        assert_eq!((local.port, local.tls), (8080, false));
        assert_eq!(local.websocket.as_deref(), Some("/"));
        assert_eq!(local.to_string(), "ws://127.0.0.1:8080/");

        let v6 = ServerAddress::from_url("wss://[::1]:4443/irc?x=1#top").unwrap();
        assert_eq!((v6.host.as_str(), v6.port), ("::1", 4443));
        assert_eq!(v6.websocket.as_deref(), Some("/irc?x=1"));
        assert_eq!(v6.to_string(), "wss://[::1]:4443/irc?x=1");

        for bad in [
            "irc.example.net",
            "https://example.org/irc",
            "wss://",
            "wss://host:port/irc",
            "wss://user@host/irc",
            "wss://host name/irc",
            "wss://host:0/",
        ] {
            assert_eq!(ServerAddress::from_url(bad), None, "{bad}");
        }
    }
}
