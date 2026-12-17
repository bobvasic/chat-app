//! The connection task: TCP and TLS transport, line framing, flood control,
//! keep-alive and reconnecting with back-off.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior, sleep, timeout};

use super::session::{Registration, Session};
use super::tls;
use crate::NetworkId;
use crate::irc::Message;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const QUIT_TIMEOUT: Duration = Duration::from_secs(2);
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

/// Where to connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAddress {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub accept_invalid_certs: bool,
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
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
}

/// Requests from the user interface to the connection.
#[derive(Debug)]
pub enum Command {
    Send(Message),
    Quit(Option<String>),
    Reconnect,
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

async fn connect(address: &ServerAddress) -> io::Result<Box<dyn Stream>> {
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

async fn drive<S: AsyncRead + AsyncWrite + Unpin + Send>(
    stream: S,
    session: &mut Session,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    emit: &(impl Fn(NetEvent) + Sync),
    config: &ConnectionConfig,
) -> Outcome {
    let (mut reader, mut writer) = tokio::io::split(stream);
    let mut queue = SendQueue::new(Instant::now());
    for msg in session.start() {
        queue.push_urgent(msg);
    }
    let mut inbox = LineBuffer::default();
    let mut chunk = vec![0u8; 8192];
    let mut last_activity = Instant::now();
    let mut ping_sent: Option<Instant> = None;
    let mut server_error: Option<String> = None;
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        if let Err(err) = flush(&mut writer, &mut queue).await {
            return Outcome::Lost(format!("Connection lost: {err}"));
        }
        tokio::select! {
            read = reader.read(&mut chunk) => {
                let count = match read {
                    Ok(0) => {
                        return Outcome::Lost(
                            server_error.unwrap_or_else(|| "Connection closed by the server".into()),
                        );
                    }
                    Ok(count) => count,
                    Err(err) => return Outcome::Lost(format!("Connection lost: {err}")),
                };
                last_activity = Instant::now();
                ping_sent = None;
                if !inbox.extend(&chunk[..count]) {
                    return Outcome::Lost("The server sent an overlong line".into());
                }
                while let Some(line) = inbox.next_line() {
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
                    quit(&mut reader, &mut writer, &reason).await;
                    return Outcome::Quit;
                }
                Some(Command::Reconnect) => {
                    quit(&mut reader, &mut writer, "Reconnecting").await;
                    return Outcome::Reconnect;
                }
                None => {
                    quit(&mut reader, &mut writer, &config.quit_message).await;
                    return Outcome::Quit;
                }
            },
            _ = ticker.tick() => {
                let now = Instant::now();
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

async fn flush<W: AsyncWrite + Unpin>(writer: &mut W, queue: &mut SendQueue) -> io::Result<()> {
    let mut wrote = false;
    while let Some(msg) = queue.pop(Instant::now()) {
        let mut line = msg.to_wire();
        log::trace!(">> {}", redact(&msg, &line));
        line.push_str("\r\n");
        with_timeout(writer.write_all(line.as_bytes())).await?;
        wrote = true;
    }
    if wrote {
        with_timeout(writer.flush()).await?;
    }
    Ok(())
}

async fn with_timeout(io: impl Future<Output = io::Result<()>>) -> io::Result<()> {
    timeout(WRITE_TIMEOUT, io)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the server stopped reading"))?
}

/// Sends QUIT and waits briefly for the server to close its side, so the
/// message is delivered before the socket goes away.
async fn quit<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    reader: &mut R,
    writer: &mut W,
    reason: &str,
) {
    let line = format!("{}\r\n", Message::new("QUIT", &[reason]).to_wire());
    let _ = timeout(QUIT_TIMEOUT, async {
        writer.write_all(line.as_bytes()).await?;
        writer.flush().await?;
        let mut sink = [0u8; 1024];
        while reader.read(&mut sink).await? > 0 {}
        Ok::<(), io::Error>(())
    })
    .await;
    let _ = timeout(QUIT_TIMEOUT, writer.shutdown()).await;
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
        };
        assert_eq!(address.to_string(), "irc.example.net:6697");
        let v6 = ServerAddress {
            host: "::1".into(),
            ..address
        };
        assert_eq!(v6.to_string(), "[::1]:6697");
    }
}
