//! The client model: networks, their conversations (buffers), the users in
//! them and the lines shown. It turns protocol messages into a list of
//! [`Change`]s that the user interface applies.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use chrono::{DateTime, Local, TimeZone};

use crate::NetworkId;
use crate::irc::{CaseMapping, ISupport, Message, Source, ctcp, format};
use crate::net::{NetEvent, Refusal};

/// How many recent speakers each channel remembers for nickname completion.
const RECENT_SPEAKERS: usize = 30;
/// Longest notification text.
const NOTIFICATION_CHARS: usize = 200;
/// Spoken lines each conversation keeps for catch-up summaries.
const HISTORY_LINES: usize = 500;

/// Identifies a buffer for as long as the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BufferId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferKind {
    /// Messages from the server itself.
    Server,
    Channel,
    /// A private conversation with one user.
    Query,
}

/// Connection state of a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Disconnected,
    Connecting,
    /// Connected, logging in.
    Registering,
    Connected,
    /// Waiting to reconnect; the value is the delay in seconds.
    Waiting(u64),
    /// The server turned the login away. Nothing more happens until the user
    /// changes the network's settings or connects again.
    Refused(Refusal),
}

impl Status {
    pub fn describe(self) -> String {
        match self {
            Self::Disconnected => "Disconnected".into(),
            Self::Connecting => "Connecting…".into(),
            Self::Registering => "Logging in…".into(),
            Self::Connected => "Connected".into(),
            Self::Waiting(0) => "Reconnecting…".into(),
            Self::Waiting(seconds) => {
                format!(
                    "Reconnecting in {}",
                    human_duration(Duration::from_secs(seconds))
                )
            }
            Self::Refused(Refusal::AccountRequired) => "Login needed".into(),
            Self::Refused(Refusal::LoginFailed) => "Login failed".into(),
            Self::Refused(Refusal::PasswordIncorrect) => "Wrong server password".into(),
        }
    }

    /// Offline, with no attempt to connect under way or planned.
    pub fn is_stopped(self) -> bool {
        matches!(self, Self::Disconnected | Self::Refused(_))
    }
}

/// What to tell the user when a server turned the login away.
pub fn refusal_message(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::AccountRequired => "Log in to your account to use this network",
        Refusal::LoginFailed => "Your account name or password was not accepted",
        Refusal::PasswordIncorrect => "The server password was not accepted",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Message,
    Action,
    Notice,
    Join,
    Part,
    Quit,
    Kick,
    Nick,
    Mode,
    Topic,
    Info,
    Error,
    /// An answer from the assistant, a summary or a translation.
    Assistant,
    /// What a link in the previous message points to.
    Preview,
}

impl LineKind {
    /// Lines that are conversation rather than events.
    pub fn is_message(self) -> bool {
        matches!(self, Self::Message | Self::Action | Self::Notice)
    }

    /// Joins, parts and quits, which the user can hide.
    pub fn is_event(self) -> bool {
        matches!(self, Self::Join | Self::Part | Self::Quit)
    }
}

/// One line in a buffer.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub time: DateTime<Local>,
    pub kind: LineKind,
    /// Who said or did it.
    pub nick: Option<String>,
    /// The text, which may contain formatting codes.
    pub text: String,
    pub from_self: bool,
    /// The line mentions us.
    pub highlight: bool,
    /// Said before we joined: played back from the server's history. It
    /// takes its place by time and is never counted as unread.
    pub history: bool,
}

impl Line {
    pub fn new(
        time: DateTime<Local>,
        kind: LineKind,
        nick: Option<&str>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            time,
            kind,
            nick: nick.filter(|nick| !nick.is_empty()).map(str::to_string),
            text: text.into(),
            from_self: false,
            highlight: false,
            history: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub nick: String,
    /// Membership prefixes such as `@` or `+`, highest rank first.
    pub prefixes: String,
    pub away: bool,
}

#[derive(Debug)]
pub struct Buffer {
    pub id: BufferId,
    pub kind: BufferKind,
    pub name: String,
    pub topic: Option<String>,
    /// For channels: whether we are in it.
    pub joined: bool,
    pub unread: u32,
    pub highlights: u32,
    users: HashMap<String, User>,
    recent: VecDeque<String>,
    history: VecDeque<Spoken>,
}

/// A line someone said, kept as plain text for summaries and translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spoken {
    pub time: DateTime<Local>,
    pub nick: String,
    pub text: String,
    pub from_self: bool,
}

/// How a line is kept for summaries: plain text, actions marked with `*`.
fn spoken_text(line: &Line) -> String {
    let text = format::strip(&line.text);
    if line.kind == LineKind::Action {
        format!("* {text}")
    } else {
        text
    }
}

/// Lines from history count as repeats of lines shown within this long.
const REPEAT_WINDOW_SECONDS: i64 = 120;

impl Buffer {
    /// Whether the same person already said the same thing around then.
    fn has_spoken(&self, line: &Line) -> bool {
        let nick = line.nick.as_deref().unwrap_or_default();
        let text = spoken_text(line);
        self.history.iter().rev().take(HISTORY_LINES).any(|spoken| {
            spoken.nick == nick
                && spoken.text == text
                && (spoken.time - line.time).num_seconds().abs() <= REPEAT_WINDOW_SECONDS
        })
    }

    fn new(id: BufferId, kind: BufferKind, name: &str) -> Self {
        Self {
            id,
            kind,
            name: name.to_string(),
            topic: None,
            joined: false,
            unread: 0,
            highlights: 0,
            users: HashMap::new(),
            recent: VecDeque::new(),
            history: VecDeque::new(),
        }
    }

    pub fn user_count(&self) -> usize {
        self.users.len()
    }

    pub fn users(&self) -> impl Iterator<Item = &User> {
        self.users.values()
    }

    /// Nicknames that spoke recently, most recent first.
    pub fn recent_speakers(&self) -> impl Iterator<Item = &str> {
        self.recent.iter().map(String::as_str)
    }

    /// The last `count` things said here, oldest first.
    pub fn history(&self, count: usize) -> impl Iterator<Item = &Spoken> {
        self.history
            .iter()
            .skip(self.history.len().saturating_sub(count))
    }

    /// The newest message from someone else.
    pub fn last_from_others(&self) -> Option<&Spoken> {
        self.history.iter().rev().find(|spoken| !spoken.from_self)
    }

    fn note_speaker(&mut self, nick: &str) {
        self.recent.retain(|known| known != nick);
        self.recent.push_front(nick.to_string());
        self.recent.truncate(RECENT_SPEAKERS);
    }
}

#[derive(Debug)]
pub struct Network {
    pub id: NetworkId,
    pub name: String,
    pub status: Status,
    pub nick: String,
    /// Our `user@host` as the server sees it, once known.
    pub userhost: Option<String>,
    pub isupport: ISupport,
    pub away: bool,
    buffers: Vec<Buffer>,
    pending_names: HashMap<String, Vec<User>>,
    /// Open batches of chat history, by reference.
    history_batches: HashSet<String>,
}

/// Something the user interface has to update.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Buffers of the network were added, removed or renamed.
    Layout(NetworkId),
    BufferRemoved(BufferId),
    Line(BufferId, Line),
    Topic(BufferId),
    Users(BufferId),
    /// Unread counts or joined state changed.
    Activity(BufferId),
    Status(NetworkId),
    /// Our nickname changed.
    Nick(NetworkId),
    Notify {
        buffer: BufferId,
        title: String,
        body: String,
    },
    SelfJoined {
        network: NetworkId,
        channel: String,
    },
    SelfParted {
        network: NetworkId,
        channel: String,
    },
}

/// What the user is looking at, which decides what counts as unread.
#[derive(Debug, Clone, Copy)]
struct View {
    active: Option<BufferId>,
    focused: bool,
}

/// All networks and their buffers.
#[derive(Debug, Default)]
pub struct State {
    networks: Vec<Network>,
    next_buffer: u64,
    active: Option<BufferId>,
    focused: bool,
}

impl State {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn networks(&self) -> &[Network] {
        &self.networks
    }

    /// How lists and dialogs name a network: its name, with the nickname
    /// when another network has the same name, like two accounts on one
    /// server.
    pub fn network_label(&self, network: &Network) -> String {
        let shared = self
            .networks
            .iter()
            .any(|other| other.id != network.id && other.name == network.name);
        if shared && !network.nick.is_empty() {
            format!("{} · {}", network.name, network.nick)
        } else {
            network.name.clone()
        }
    }

    pub fn network(&self, id: NetworkId) -> Option<&Network> {
        self.networks.iter().find(|network| network.id == id)
    }

    pub fn buffer(&self, id: BufferId) -> Option<(&Network, &Buffer)> {
        self.networks
            .iter()
            .find_map(|network| network.buffer(id).map(|buffer| (network, buffer)))
    }

    /// The buffer called `name` (a channel or a nickname) on a network.
    pub fn find_buffer(&self, network: NetworkId, name: &str) -> Option<BufferId> {
        let network = self.network(network)?;
        network
            .index_of(name)
            .map(|index| network.buffers[index].id)
    }

    fn view(&self) -> View {
        View {
            active: self.active,
            focused: self.focused,
        }
    }

    fn allocate(&mut self) -> BufferId {
        self.next_buffer += 1;
        BufferId(self.next_buffer)
    }

    pub fn add_network(&mut self, id: NetworkId, name: &str, nick: &str) -> Vec<Change> {
        let server = Buffer::new(self.allocate(), BufferKind::Server, name);
        self.networks.push(Network {
            id,
            name: name.to_string(),
            status: Status::Disconnected,
            nick: nick.to_string(),
            userhost: None,
            isupport: ISupport::default(),
            away: false,
            buffers: vec![server],
            pending_names: HashMap::new(),
            history_batches: HashSet::new(),
        });
        vec![Change::Layout(id)]
    }

    /// Updates a network's settings-derived name, and its nickname while offline.
    pub fn update_network(&mut self, id: NetworkId, name: &str, nick: &str) -> Vec<Change> {
        let Some(network) = self.networks.iter_mut().find(|network| network.id == id) else {
            return Vec::new();
        };
        network.name = name.to_string();
        network.buffers[0].name = name.to_string();
        let mut out = vec![Change::Layout(id)];
        if network.status.is_stopped() && network.nick != nick {
            network.nick = nick.to_string();
            out.push(Change::Nick(id));
        }
        out
    }

    pub fn remove_network(&mut self, id: NetworkId) -> Vec<Change> {
        let Some(index) = self.networks.iter().position(|network| network.id == id) else {
            return Vec::new();
        };
        let network = self.networks.remove(index);
        let mut out: Vec<Change> = network
            .buffers
            .iter()
            .map(|buffer| Change::BufferRemoved(buffer.id))
            .collect();
        out.push(Change::Layout(id));
        out
    }

    /// Records which buffer is shown and whether the window has focus. The
    /// shown buffer counts as read while the window has focus.
    pub fn set_view(&mut self, active: Option<BufferId>, focused: bool) -> Vec<Change> {
        self.active = active;
        self.focused = focused;
        let mut out = Vec::new();
        if let (true, Some(id)) = (focused, active)
            && let Some(buffer) = self.buffer_mut(id)
            && (buffer.unread > 0 || buffer.highlights > 0)
        {
            buffer.unread = 0;
            buffer.highlights = 0;
            out.push(Change::Activity(id));
        }
        out
    }

    fn buffer_mut(&mut self, id: BufferId) -> Option<&mut Buffer> {
        self.networks
            .iter_mut()
            .find_map(|network| network.buffers.iter_mut().find(|buffer| buffer.id == id))
    }

    pub fn handle_event(&mut self, id: NetworkId, event: &NetEvent) -> Vec<Change> {
        let view = self.view();
        let mut out = Vec::new();
        let Some(network) = self.networks.iter_mut().find(|network| network.id == id) else {
            return out;
        };
        let ids = &mut self.next_buffer;
        match event {
            NetEvent::Message(msg) => network.handle_message(msg, ids, view, &mut out),
            NetEvent::Connecting { address, attempt } => {
                network.set_status(Status::Connecting, &mut out);
                let text = if *attempt > 1 {
                    format!("Connecting to {address} (attempt {attempt})…")
                } else {
                    format!("Connecting to {address}…")
                };
                network.info(0, LineKind::Info, text, view, &mut out);
            }
            NetEvent::Connected { tls, .. } => {
                network.set_status(Status::Registering, &mut out);
                let text = if *tls {
                    "Connected securely. Logging in…"
                } else {
                    "Connected without encryption. Logging in…"
                };
                network.info(0, LineKind::Info, text.to_string(), view, &mut out);
            }
            NetEvent::Registered { .. } => {}
            NetEvent::Disconnected {
                reason,
                reconnect_in,
            } => network.disconnected(reason, *reconnect_in, view, &mut out),
            NetEvent::Refused(refusal) => {
                let text = format!("Not connected. {}.", refusal_message(*refusal));
                network.went_offline(Status::Refused(*refusal), &text, view, &mut out);
            }
        }
        out
    }

    /// Shows a message the user sent in the conversation with `target`,
    /// opening a private conversation when needed.
    pub fn own_message(
        &mut self,
        id: NetworkId,
        target: &str,
        text: &str,
        kind: LineKind,
    ) -> Vec<Change> {
        let view = self.view();
        let mut out = Vec::new();
        let Some(network) = self.networks.iter_mut().find(|network| network.id == id) else {
            return out;
        };
        let ids = &mut self.next_buffer;
        let index = match network.index_of(target) {
            Some(index) => index,
            None if network.isupport.is_channel(target) => 0,
            None => network.ensure_buffer(target, BufferKind::Query, ids, &mut out),
        };
        let mut line = Line::new(Local::now(), kind, Some(network.nick.as_str()), text);
        line.from_self = true;
        if index == 0 && kind != LineKind::Action {
            line.text = format!("→ {target}: {text}");
        }
        network.push_line(index, line, view, &mut out);
        out
    }

    /// Adds a line that comes from the app rather than the server.
    pub fn local_line(&mut self, buffer: BufferId, kind: LineKind, text: &str) -> Vec<Change> {
        let view = self.view();
        let mut out = Vec::new();
        for network in &mut self.networks {
            if let Some(index) = network.index_of_id(buffer) {
                network.info(index, kind, text.to_string(), view, &mut out);
                break;
            }
        }
        out
    }

    /// Opens (or finds) the private conversation with `nick`.
    pub fn open_query(&mut self, id: NetworkId, nick: &str) -> (Option<BufferId>, Vec<Change>) {
        let mut out = Vec::new();
        let Some(network) = self.networks.iter_mut().find(|network| network.id == id) else {
            return (None, out);
        };
        if network.isupport.is_channel(nick) || nick.is_empty() {
            return (None, out);
        }
        let index = network.ensure_buffer(nick, BufferKind::Query, &mut self.next_buffer, &mut out);
        (Some(network.buffers[index].id), out)
    }

    /// Removes a channel or query buffer. Server buffers stay.
    pub fn close_buffer(&mut self, id: BufferId) -> Vec<Change> {
        for network in &mut self.networks {
            if let Some(index) = network.index_of_id(id) {
                if network.buffers[index].kind == BufferKind::Server {
                    return Vec::new();
                }
                network.buffers.remove(index);
                return vec![Change::BufferRemoved(id), Change::Layout(network.id)];
            }
        }
        Vec::new()
    }
}

impl Network {
    pub fn buffers(&self) -> &[Buffer] {
        &self.buffers
    }

    pub fn server_buffer(&self) -> &Buffer {
        &self.buffers[0]
    }

    pub fn buffer(&self, id: BufferId) -> Option<&Buffer> {
        self.buffers.iter().find(|buffer| buffer.id == id)
    }

    pub fn casemapping(&self) -> CaseMapping {
        self.isupport.casemapping
    }

    pub fn is_me(&self, nick: &str) -> bool {
        self.isupport.casemapping.equals(nick, &self.nick)
    }

    /// Users of a channel, by rank and then by name.
    pub fn sorted_users<'a>(&self, buffer: &'a Buffer) -> Vec<&'a User> {
        let casemapping = self.isupport.casemapping;
        let mut users: Vec<&User> = buffer.users.values().collect();
        users.sort_by_cached_key(|user| {
            let rank = user
                .prefixes
                .chars()
                .next()
                .and_then(|symbol| self.isupport.rank(symbol))
                .unwrap_or(usize::MAX);
            (rank, casemapping.fold(&user.nick))
        });
        users
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        let casemapping = self.isupport.casemapping;
        let key = casemapping.fold(name);
        self.buffers.iter().position(|buffer| {
            buffer.kind != BufferKind::Server && casemapping.fold(&buffer.name) == key
        })
    }

    fn index_of_id(&self, id: BufferId) -> Option<usize> {
        self.buffers.iter().position(|buffer| buffer.id == id)
    }

    fn ensure_buffer(
        &mut self,
        name: &str,
        kind: BufferKind,
        ids: &mut u64,
        out: &mut Vec<Change>,
    ) -> usize {
        if let Some(index) = self.index_of(name) {
            return index;
        }
        *ids += 1;
        self.buffers.push(Buffer::new(BufferId(*ids), kind, name));
        out.push(Change::Layout(self.id));
        self.buffers.len() - 1
    }

    /// Where replies go that belong to no conversation: the buffer the user is
    /// looking at when it is on this network, otherwise the server buffer.
    fn reply_index(&self, view: View) -> usize {
        view.active.and_then(|id| self.index_of_id(id)).unwrap_or(0)
    }

    fn set_status(&mut self, status: Status, out: &mut Vec<Change>) {
        if self.status != status {
            self.status = status;
            out.push(Change::Status(self.id));
        }
    }

    fn info(
        &mut self,
        index: usize,
        kind: LineKind,
        text: String,
        view: View,
        out: &mut Vec<Change>,
    ) {
        self.push_line(index, Line::new(Local::now(), kind, None, text), view, out);
    }

    fn push_line(&mut self, index: usize, line: Line, view: View, out: &mut Vec<Change>) {
        let network_name = self.name.clone();
        let buffer = &mut self.buffers[index];
        let visible = view.focused && view.active == Some(buffer.id);
        let counts = line.kind.is_message() && !line.from_self && !line.history;
        let private = counts && buffer.kind == BufferKind::Query;
        if !visible && (counts || (line.highlight && !line.history)) {
            if counts {
                buffer.unread += 1;
            }
            if line.highlight || private {
                buffer.highlights += 1;
            }
            out.push(Change::Activity(buffer.id));
        }
        if !visible && !line.from_self && !line.history && (line.highlight || private) {
            let who = line.nick.clone().unwrap_or_default();
            let title = match buffer.kind {
                BufferKind::Channel => format!("{who} in {}", buffer.name),
                BufferKind::Query => who.clone(),
                BufferKind::Server => network_name,
            };
            let mut body = format::strip(&line.text);
            if line.kind == LineKind::Action {
                body = format!("{who} {body}");
            }
            out.push(Change::Notify {
                buffer: buffer.id,
                title,
                body: truncate(&body, NOTIFICATION_CHARS),
            });
        }
        if counts
            && buffer.kind == BufferKind::Channel
            && let Some(nick) = &line.nick
        {
            buffer.note_speaker(nick);
        }
        if line.kind.is_message() && buffer.kind != BufferKind::Server {
            let spoken = Spoken {
                time: line.time,
                nick: line.nick.clone().unwrap_or_default(),
                text: spoken_text(&line),
                from_self: line.from_self,
            };
            // History arrives after newer lines; keep the record in time order.
            let at = buffer.history.partition_point(|s| s.time <= spoken.time);
            buffer.history.insert(at, spoken);
            if buffer.history.len() > HISTORY_LINES {
                buffer.history.pop_front();
            }
        }
        out.push(Change::Line(buffer.id, line));
    }

    fn handle_message(&mut self, msg: &Message, ids: &mut u64, view: View, out: &mut Vec<Change>) {
        let time = msg
            .tag("time")
            .and_then(parse_server_time)
            .unwrap_or_else(Local::now);
        let nick = msg.source_nick().unwrap_or("");
        match msg.command.as_str() {
            // ERROR comes just before the server closes the connection, and
            // the line that reports the disconnection gives its reason.
            "PING" | "PONG" | "CAP" | "AUTHENTICATE" | "CHGHOST" | "ACCOUNT" | "SETNAME"
            | "TAGMSG" | "908" | "ERROR" => {}
            "BATCH" => match msg.param(0) {
                Some(open) if open.starts_with('+') && msg.param(1) == Some("chathistory") => {
                    self.history_batches.insert(open[1..].to_string());
                }
                Some(close) if close.starts_with('-') => {
                    self.history_batches.remove(&close[1..]);
                }
                _ => {}
            },
            // Standard replies; history requests that fail need no attention.
            "FAIL" | "WARN" if msg.param(0) != Some("CHATHISTORY") => {
                let kind = if msg.command == "FAIL" {
                    LineKind::Error
                } else {
                    LineKind::Info
                };
                let text = msg.params.last().cloned().unwrap_or_default();
                let index = self.reply_index(view);
                self.push_line(index, Line::new(time, kind, None, text), view, out);
            }
            "001" => {
                if let Some(me) = msg.param(0)
                    && self.nick != me
                {
                    self.nick = me.to_string();
                    out.push(Change::Nick(self.id));
                }
                self.set_status(Status::Connected, out);
                self.server_text(0, msg, time, view, out);
            }
            "005" => {
                if msg.params.len() > 2 {
                    let tokens = &msg.params[1..msg.params.len() - 1];
                    self.isupport
                        .apply_tokens(tokens.iter().map(String::as_str));
                }
            }
            "JOIN" => self.on_join(msg, nick, time, ids, view, out),
            "PART" => self.on_part(msg, nick, time, view, out),
            "QUIT" => self.on_quit(msg, nick, time, view, out),
            "NICK" => self.on_nick(msg, nick, time, view, out),
            "KICK" => self.on_kick(msg, nick, time, view, out),
            "MODE" => self.on_mode(msg, nick, time, view, out),
            "TOPIC" => self.on_topic(msg, nick, time, view, out),
            "PRIVMSG" | "NOTICE" => self.on_privmsg(msg, nick, time, ids, view, out),
            "AWAY" => self.on_away(msg, nick, out),
            "INVITE" => {
                let channel = msg.param(1).unwrap_or_default();
                let mut line = Line::new(
                    time,
                    LineKind::Info,
                    Some(nick),
                    format!("{nick} invites you to {channel}"),
                );
                line.highlight = true;
                let index = self.reply_index(view);
                self.push_line(index, line, view, out);
            }
            "WALLOPS" => {
                let text = format!("Wallops from {nick}: {}", msg.param(0).unwrap_or_default());
                self.push_line(0, Line::new(time, LineKind::Info, None, text), view, out);
            }
            "331" => {
                if let Some(index) = msg.param(1).and_then(|channel| self.index_of(channel)) {
                    self.buffers[index].topic = None;
                    out.push(Change::Topic(self.buffers[index].id));
                    self.push_line(
                        index,
                        Line::new(time, LineKind::Topic, None, "No topic is set"),
                        view,
                        out,
                    );
                }
            }
            "332" => {
                let (Some(channel), Some(topic)) = (msg.param(1), msg.param(2)) else {
                    return;
                };
                match self.index_of(channel) {
                    Some(index) => {
                        self.buffers[index].topic = (!topic.is_empty()).then(|| topic.to_string());
                        out.push(Change::Topic(self.buffers[index].id));
                        self.push_line(
                            index,
                            Line::new(time, LineKind::Topic, None, format!("Topic: {topic}")),
                            view,
                            out,
                        );
                    }
                    None => {
                        let index = self.reply_index(view);
                        let text = format!("Topic of {channel}: {topic}");
                        self.push_line(
                            index,
                            Line::new(time, LineKind::Topic, None, text),
                            view,
                            out,
                        );
                    }
                }
            }
            "333" => {
                let (Some(channel), Some(setter)) = (msg.param(1), msg.param(2)) else {
                    return;
                };
                let setter = setter.split('!').next().unwrap_or(setter);
                let mut text = format!("Topic set by {setter}");
                if let Some(when) = msg.param(3).and_then(format_timestamp) {
                    text.push_str(&format!(" on {when}"));
                }
                let index = self
                    .index_of(channel)
                    .unwrap_or_else(|| self.reply_index(view));
                self.push_line(
                    index,
                    Line::new(time, LineKind::Topic, None, text),
                    view,
                    out,
                );
            }
            "353" => self.on_names(msg),
            "366" => self.on_end_of_names(msg, time, view, out),
            "301" => {
                let (Some(target), Some(text)) = (msg.param(1), msg.param(2)) else {
                    return;
                };
                let index = self
                    .index_of(target)
                    .unwrap_or_else(|| self.reply_index(view));
                let text = format!("{target} is away: {text}");
                self.push_line(
                    index,
                    Line::new(time, LineKind::Info, None, text),
                    view,
                    out,
                );
            }
            "305" | "306" => {
                self.away = msg.command == "306";
                let index = self.reply_index(view);
                self.server_text(index, msg, time, view, out);
            }
            "311" => self.whois(msg, view, out, |p| {
                let realname = p.get(5).map(String::as_str).unwrap_or_default();
                Some(format!(
                    "{} is {}@{} ({realname})",
                    p[1],
                    p.get(2)?,
                    p.get(3)?
                ))
            }),
            "312" => self.whois(msg, view, out, |p| {
                let info = p.get(3).map(String::as_str).unwrap_or_default();
                Some(format!("{} is connected to {} ({info})", p[1], p.get(2)?))
            }),
            "317" => self.whois(msg, view, out, |p| {
                let idle = p.get(2)?.parse::<u64>().ok()?;
                let mut text = format!(
                    "{} has been idle for {}",
                    p[1],
                    human_duration(Duration::from_secs(idle))
                );
                if let Some(signon) = p.get(3).and_then(|value| format_timestamp(value)) {
                    text.push_str(&format!(", signed on {signon}"));
                }
                Some(text)
            }),
            "319" => self.whois(msg, view, out, |p| {
                Some(format!("{} is on {}", p[1], p.get(2)?))
            }),
            "330" => self.whois(msg, view, out, |p| {
                Some(format!("{} is logged in as {}", p[1], p.get(2)?))
            }),
            "318" => self.whois(msg, view, out, |p| {
                Some(format!("End of information about {}", p[1]))
            }),
            "321" => {}
            "322" => {
                let (Some(channel), Some(users)) = (msg.param(1), msg.param(2)) else {
                    return;
                };
                let topic = msg.param(3).unwrap_or_default();
                let text = format!("{channel} ({users} users): {topic}");
                self.push_line(0, Line::new(time, LineKind::Info, None, text), view, out);
            }
            "324" => {
                let Some(channel) = msg.param(1) else { return };
                let modes = msg.params.get(2..).unwrap_or_default().join(" ");
                let index = self
                    .index_of(channel)
                    .unwrap_or_else(|| self.reply_index(view));
                let text = format!("Channel modes: {modes}");
                self.push_line(
                    index,
                    Line::new(time, LineKind::Mode, None, text),
                    view,
                    out,
                );
            }
            "329" => {
                let (Some(channel), Some(when)) =
                    (msg.param(1), msg.param(2).and_then(format_timestamp))
                else {
                    return;
                };
                let index = self
                    .index_of(channel)
                    .unwrap_or_else(|| self.reply_index(view));
                let text = format!("Channel created on {when}");
                self.push_line(
                    index,
                    Line::new(time, LineKind::Info, None, text),
                    view,
                    out,
                );
            }
            "341" => {
                let (Some(invited), Some(channel)) = (msg.param(1), msg.param(2)) else {
                    return;
                };
                let index = self
                    .index_of(channel)
                    .unwrap_or_else(|| self.reply_index(view));
                let text = format!("Invited {invited} to {channel}");
                self.push_line(
                    index,
                    Line::new(time, LineKind::Info, None, text),
                    view,
                    out,
                );
            }
            // Logged in: 900 names the account; 903 only repeats it.
            "900" => {
                let text = match msg.param(2) {
                    Some(account) => format!("Logged in as {account}"),
                    None => "Logged in to your account".to_string(),
                };
                self.push_line(0, Line::new(time, LineKind::Info, None, text), view, out);
            }
            "903" => {}
            "902" | "904" | "905" | "906" => {
                let text = format!(
                    "Could not log in to your account: {}",
                    msg.params.last().map(String::as_str).unwrap_or_default()
                );
                self.push_line(0, Line::new(time, LineKind::Error, None, text), view, out);
            }
            command if is_numeric(command) => {
                let code: u16 = command.parse().unwrap_or(0);
                if (400..600).contains(&code) {
                    // Errors go to the buffer they are about, or where the user looks.
                    let index = msg
                        .param(1)
                        .and_then(|subject| self.index_of(subject))
                        .unwrap_or_else(|| self.reply_index(view));
                    let text = msg.params.get(1..).unwrap_or_default().join(" ");
                    self.push_line(
                        index,
                        Line::new(time, LineKind::Error, None, text),
                        view,
                        out,
                    );
                } else {
                    self.server_text(0, msg, time, view, out);
                }
            }
            _ => {}
        }
    }

    /// A numeric reply's text, without our nickname in front.
    fn server_text(
        &mut self,
        index: usize,
        msg: &Message,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let text = match msg.command.as_str() {
            // Server name, version and mode letters: 002 already says the version.
            "004" => String::new(),
            // User counts: the numbers come again in the sentence after them.
            "265" | "266" => msg.params.last().cloned().unwrap_or_default(),
            _ => msg.params.get(1..).unwrap_or_default().join(" "),
        };
        if !text.is_empty() {
            self.push_line(
                index,
                Line::new(time, LineKind::Info, None, text),
                view,
                out,
            );
        }
    }

    /// Shows a WHOIS reply where the user is looking. `describe` gets the
    /// parameters, the second of which is the nickname asked about.
    fn whois(
        &mut self,
        msg: &Message,
        view: View,
        out: &mut Vec<Change>,
        describe: impl Fn(&[String]) -> Option<String>,
    ) {
        if msg.params.len() < 2 {
            return;
        }
        if let Some(text) = describe(&msg.params) {
            let index = self.reply_index(view);
            self.push_line(
                index,
                Line::new(Local::now(), LineKind::Info, None, text),
                view,
                out,
            );
        }
    }

    fn on_join(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        ids: &mut u64,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let Some(channel) = msg.param(0) else { return };
        let userhost = msg.source.as_ref().and_then(Source::userhost);
        if self.is_me(nick) {
            if userhost.is_some() {
                self.userhost = userhost;
            }
            let index = self.ensure_buffer(channel, BufferKind::Channel, ids, out);
            let buffer = &mut self.buffers[index];
            if buffer.name != channel {
                buffer.name = channel.to_string();
                out.push(Change::Layout(self.id));
            }
            buffer.joined = true;
            buffer.users.clear();
            out.push(Change::Users(buffer.id));
            out.push(Change::Activity(buffer.id));
            let line = Line::new(
                time,
                LineKind::Join,
                Some(nick),
                format!("You joined {channel}"),
            );
            self.push_line(index, line, view, out);
            out.push(Change::SelfJoined {
                network: self.id,
                channel: channel.to_string(),
            });
        } else if let Some(index) = self.index_of(channel) {
            let key = self.isupport.casemapping.fold(nick);
            let buffer = &mut self.buffers[index];
            buffer.users.insert(
                key,
                User {
                    nick: nick.to_string(),
                    prefixes: String::new(),
                    away: false,
                },
            );
            out.push(Change::Users(buffer.id));
            let who = match userhost {
                Some(userhost) => format!("{nick} ({userhost}) joined"),
                None => format!("{nick} joined"),
            };
            self.push_line(
                index,
                Line::new(time, LineKind::Join, Some(nick), who),
                view,
                out,
            );
        }
    }

    fn on_part(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let Some(channel) = msg.param(0) else { return };
        let Some(index) = self.index_of(channel) else {
            return;
        };
        let suffix = reason_suffix(msg.param(1));
        if self.is_me(nick) {
            let buffer = &mut self.buffers[index];
            buffer.joined = false;
            buffer.users.clear();
            out.push(Change::Users(buffer.id));
            out.push(Change::Activity(buffer.id));
            let line = Line::new(
                time,
                LineKind::Part,
                Some(nick),
                format!("You left {channel}{suffix}"),
            );
            self.push_line(index, line, view, out);
            out.push(Change::SelfParted {
                network: self.id,
                channel: channel.to_string(),
            });
        } else {
            let key = self.isupport.casemapping.fold(nick);
            let buffer = &mut self.buffers[index];
            if buffer.users.remove(&key).is_some() {
                out.push(Change::Users(buffer.id));
            }
            let who = match msg.source.as_ref().and_then(Source::userhost) {
                Some(userhost) => format!("{nick} ({userhost}) left{suffix}"),
                None => format!("{nick} left{suffix}"),
            };
            self.push_line(
                index,
                Line::new(time, LineKind::Part, Some(nick), who),
                view,
                out,
            );
        }
    }

    fn on_quit(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        if self.is_me(nick) {
            return;
        }
        let casemapping = self.isupport.casemapping;
        let key = casemapping.fold(nick);
        let text = format!("{nick} quit{}", reason_suffix(msg.param(0)));
        for index in 0..self.buffers.len() {
            let buffer = &mut self.buffers[index];
            let affected = match buffer.kind {
                BufferKind::Channel => {
                    let removed = buffer.users.remove(&key).is_some();
                    if removed {
                        out.push(Change::Users(buffer.id));
                    }
                    removed
                }
                BufferKind::Query => casemapping.fold(&buffer.name) == key,
                BufferKind::Server => false,
            };
            if affected {
                let line = Line::new(time, LineKind::Quit, Some(nick), text.clone());
                self.push_line(index, line, view, out);
            }
        }
    }

    fn on_nick(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let Some(new) = msg.param(0) else { return };
        let casemapping = self.isupport.casemapping;
        let old_key = casemapping.fold(nick);
        let new_key = casemapping.fold(new);
        let me = self.is_me(nick);
        if me {
            self.nick = new.to_string();
            out.push(Change::Nick(self.id));
        }
        let text = if me {
            format!("You are now known as {new}")
        } else {
            format!("{nick} is now known as {new}")
        };
        // Rename the private conversation too, unless one with the new name exists.
        let rename_query = old_key == new_key || self.index_of(new).is_none();
        let mut layout = false;
        for index in 0..self.buffers.len() {
            let buffer = &mut self.buffers[index];
            let affected = match buffer.kind {
                BufferKind::Server => me,
                BufferKind::Channel => match buffer.users.remove(&old_key) {
                    Some(mut user) => {
                        user.nick = new.to_string();
                        buffer.users.insert(new_key.clone(), user);
                        for speaker in &mut buffer.recent {
                            if casemapping.fold(speaker) == old_key {
                                *speaker = new.to_string();
                            }
                        }
                        out.push(Change::Users(buffer.id));
                        true
                    }
                    None => false,
                },
                BufferKind::Query => {
                    let matches = casemapping.fold(&buffer.name) == old_key;
                    if matches && rename_query {
                        buffer.name = new.to_string();
                        layout = true;
                    }
                    matches
                }
            };
            if affected {
                let line = Line::new(time, LineKind::Nick, Some(nick), text.clone());
                self.push_line(index, line, view, out);
            }
        }
        if layout {
            out.push(Change::Layout(self.id));
        }
    }

    fn on_kick(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let (Some(channel), Some(victim)) = (msg.param(0), msg.param(1)) else {
            return;
        };
        let Some(index) = self.index_of(channel) else {
            return;
        };
        let suffix = reason_suffix(msg.param(2));
        if self.is_me(victim) {
            let buffer = &mut self.buffers[index];
            buffer.joined = false;
            buffer.users.clear();
            out.push(Change::Users(buffer.id));
            out.push(Change::Activity(buffer.id));
            let mut line = Line::new(
                time,
                LineKind::Kick,
                Some(nick),
                format!("You were kicked from {channel} by {nick}{suffix}"),
            );
            line.highlight = true;
            self.push_line(index, line, view, out);
        } else {
            let key = self.isupport.casemapping.fold(victim);
            let buffer = &mut self.buffers[index];
            if buffer.users.remove(&key).is_some() {
                out.push(Change::Users(buffer.id));
            }
            let text = format!("{victim} was kicked by {nick}{suffix}");
            self.push_line(
                index,
                Line::new(time, LineKind::Kick, Some(victim), text),
                view,
                out,
            );
        }
    }

    fn on_mode(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let Some(target) = msg.param(0) else { return };
        let modes = msg.params.get(1..).unwrap_or_default().join(" ");
        let who = if nick.is_empty() { "The server" } else { nick };
        if !self.isupport.is_channel(target) {
            let text = format!("{who} sets mode {modes} on {target}");
            self.push_line(0, Line::new(time, LineKind::Mode, None, text), view, out);
            return;
        }
        let Some(index) = self.index_of(target) else {
            return;
        };
        let casemapping = self.isupport.casemapping;
        let params = msg.params.get(2..).unwrap_or_default();
        let mut users_changed = false;
        for change in self
            .isupport
            .parse_mode_changes(msg.param(1).unwrap_or_default(), params)
        {
            let (Some(symbol), Some(param)) =
                (self.isupport.symbol_for_mode(change.mode), change.param)
            else {
                continue;
            };
            if let Some(user) = self.buffers[index].users.get_mut(&casemapping.fold(param)) {
                let mut prefixes = user.prefixes.clone();
                if change.adding {
                    prefixes.push(symbol);
                } else {
                    prefixes.retain(|c| c != symbol);
                }
                user.prefixes = self.isupport.sort_prefixes(&prefixes);
                users_changed = true;
            }
        }
        if users_changed {
            out.push(Change::Users(self.buffers[index].id));
        }
        let text = format!("{who} sets mode {modes}");
        self.push_line(
            index,
            Line::new(time, LineKind::Mode, Some(nick), text),
            view,
            out,
        );
    }

    fn on_topic(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let Some(channel) = msg.param(0) else { return };
        let Some(index) = self.index_of(channel) else {
            return;
        };
        let topic = msg.param(1).unwrap_or_default();
        let buffer = &mut self.buffers[index];
        buffer.topic = (!topic.is_empty()).then(|| topic.to_string());
        out.push(Change::Topic(buffer.id));
        let text = if topic.is_empty() {
            format!("{nick} cleared the topic")
        } else {
            format!("{nick} changed the topic to: {topic}")
        };
        self.push_line(
            index,
            Line::new(time, LineKind::Topic, Some(nick), text),
            view,
            out,
        );
    }

    fn on_privmsg(
        &mut self,
        msg: &Message,
        nick: &str,
        time: DateTime<Local>,
        ids: &mut u64,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let (Some(target), Some(text)) = (msg.param(0), msg.param(1)) else {
            return;
        };
        let notice = msg.command == "NOTICE";
        let statusmsg = self.isupport.statusmsg.clone();
        let target = target.trim_start_matches(|c| statusmsg.contains(c));

        let mut kind = if notice {
            LineKind::Notice
        } else {
            LineKind::Message
        };
        let mut body = text.to_string();
        let history = msg
            .tag("batch")
            .is_some_and(|batch| self.history_batches.contains(batch));
        if let Some((command, args)) = ctcp::parse(text) {
            if command == "ACTION" && !notice {
                kind = LineKind::Action;
                body = args;
            } else if history {
                // Old requests and replies are of no interest now.
                return;
            } else {
                // Requests are answered automatically; replies are shown.
                let (index, text) = if notice {
                    (
                        self.reply_index(view),
                        format!("CTCP {command} reply from {nick}: {args}"),
                    )
                } else {
                    (0, format!("{nick} sent a CTCP {command} request"))
                };
                self.push_line(
                    index,
                    Line::new(time, LineKind::Info, None, text),
                    view,
                    out,
                );
                return;
            }
        }

        let from_server = nick.is_empty() || msg.source.as_ref().is_some_and(Source::is_server);
        let to_channel = self.isupport.is_channel(target);
        if notice && !to_channel && (from_server || self.status != Status::Connected) {
            let line = Line::new(time, LineKind::Notice, Some(nick), body);
            self.push_line(0, line, view, out);
            return;
        }

        let from_self = !nick.is_empty() && self.is_me(nick);
        let index = if to_channel {
            match self.index_of(target) {
                Some(index) => index,
                None if notice => self.reply_index(view),
                None => self.ensure_buffer(target, BufferKind::Channel, ids, out),
            }
        } else if from_self {
            // Our own message to someone else, echoed back by a bouncer.
            self.ensure_buffer(target, BufferKind::Query, ids, out)
        } else if notice {
            // Services and bots: their conversation if open, else where the user looks.
            self.index_of(nick)
                .unwrap_or_else(|| self.reply_index(view))
        } else {
            self.ensure_buffer(nick, BufferKind::Query, ids, out)
        };

        let mut line = Line::new(time, kind, Some(nick), body);
        line.from_self = from_self;
        line.history = history;
        line.highlight = !from_self
            && mentions(
                &format::strip(&line.text),
                &self.nick,
                self.isupport.casemapping,
            );
        // After a reconnect, history can repeat lines we already show.
        if history && self.buffers[index].has_spoken(&line) {
            return;
        }
        self.push_line(index, line, view, out);
    }

    fn on_away(&mut self, msg: &Message, nick: &str, out: &mut Vec<Change>) {
        let away = msg.param(0).is_some_and(|text| !text.is_empty());
        let key = self.isupport.casemapping.fold(nick);
        for buffer in &mut self.buffers {
            if let Some(user) = buffer.users.get_mut(&key)
                && user.away != away
            {
                user.away = away;
                out.push(Change::Users(buffer.id));
            }
        }
    }

    fn on_names(&mut self, msg: &Message) {
        let count = msg.params.len();
        if count < 3 {
            return;
        }
        let channel = &msg.params[count - 2];
        let key = self.isupport.casemapping.fold(channel);
        let mut users = Vec::new();
        for entry in msg.params[count - 1].split_whitespace() {
            let (prefixes, rest) = self.isupport.split_prefixes(entry);
            // With userhost-in-names, entries look like nick!user@host.
            let nick = rest.split('!').next().unwrap_or(rest);
            if nick.is_empty() {
                continue;
            }
            users.push(User {
                nick: nick.to_string(),
                prefixes: self.isupport.sort_prefixes(prefixes),
                away: false,
            });
        }
        self.pending_names.entry(key).or_default().extend(users);
    }

    fn on_end_of_names(
        &mut self,
        msg: &Message,
        time: DateTime<Local>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let Some(channel) = msg.param(1) else { return };
        let casemapping = self.isupport.casemapping;
        let users = self
            .pending_names
            .remove(&casemapping.fold(channel))
            .unwrap_or_default();
        match self.index_of(channel) {
            Some(index) => {
                let buffer = &mut self.buffers[index];
                buffer.users = users
                    .into_iter()
                    .map(|user| (casemapping.fold(&user.nick), user))
                    .collect();
                out.push(Change::Users(buffer.id));
            }
            None => {
                let list: Vec<String> = users
                    .iter()
                    .map(|user| format!("{}{}", user.prefixes, user.nick))
                    .collect();
                let text = format!("Users on {channel}: {}", list.join(" "));
                let index = self.reply_index(view);
                self.push_line(
                    index,
                    Line::new(time, LineKind::Info, None, text),
                    view,
                    out,
                );
            }
        }
    }

    fn disconnected(
        &mut self,
        reason: &str,
        reconnect_in: Option<Duration>,
        view: View,
        out: &mut Vec<Change>,
    ) {
        let status = match reconnect_in {
            Some(delay) => Status::Waiting(delay.as_secs()),
            None => Status::Disconnected,
        };
        let text = match reconnect_in {
            Some(delay) if !delay.is_zero() => {
                format!("{reason}. Reconnecting in {}…", human_duration(delay))
            }
            _ => reason.to_string(),
        };
        self.went_offline(status, &text, view, out);
    }

    /// Takes the network offline: channels are left, and `text` says why.
    fn went_offline(&mut self, status: Status, text: &str, view: View, out: &mut Vec<Change>) {
        let was_online = self.status == Status::Connected;
        self.set_status(status, out);
        self.pending_names.clear();
        for index in 0..self.buffers.len() {
            let buffer = &mut self.buffers[index];
            if buffer.kind == BufferKind::Channel {
                if buffer.joined {
                    buffer.joined = false;
                    out.push(Change::Activity(buffer.id));
                }
                if !buffer.users.is_empty() {
                    buffer.users.clear();
                    out.push(Change::Users(buffer.id));
                }
            }
            // Repeated failed attempts only go to the server buffer.
            if index == 0 || was_online {
                let line = Line::new(Local::now(), LineKind::Error, None, text);
                self.push_line(index, line, view, out);
            }
        }
    }
}

/// Whether `text` mentions `nick` as a whole word.
pub fn mentions(text: &str, nick: &str, casemapping: CaseMapping) -> bool {
    if nick.is_empty() {
        return false;
    }
    let haystack = casemapping.fold(text);
    let needle = casemapping.fold(nick);
    let nick_char = |c: char| c.is_alphanumeric() || "[]\\`_^{|}-".contains(c);
    let mut from = 0;
    while let Some(position) = haystack[from..].find(&needle) {
        let start = from + position;
        let end = start + needle.len();
        let clear_before = haystack[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !nick_char(c));
        let clear_after = haystack[end..].chars().next().is_none_or(|c| !nick_char(c));
        if clear_before && clear_after {
            return true;
        }
        from = start + haystack[start..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// A stable colour slot for a nickname.
pub fn nick_color_index(nick: &str, slots: usize) -> usize {
    let mut hash: u32 = 5381;
    for byte in nick.to_ascii_lowercase().bytes() {
        hash = hash.wrapping_mul(33) ^ u32::from(byte);
    }
    hash as usize % slots.max(1)
}

/// "45 s", "3 min 20 s", "2 h 5 min".
pub fn human_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 if seconds.is_multiple_of(60) => format!("{} min", seconds / 60),
        60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ if seconds % 3600 < 60 => format!("{} h", seconds / 3600),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

fn is_numeric(command: &str) -> bool {
    command.len() == 3 && command.bytes().all(|b| b.is_ascii_digit())
}

fn reason_suffix(reason: Option<&str>) -> String {
    match reason {
        Some(reason) if !reason.is_empty() => format!(" ({reason})"),
        _ => String::new(),
    }
}

fn parse_server_time(value: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|time| time.with_timezone(&Local))
}

fn format_timestamp(value: &str) -> Option<String> {
    let seconds: i64 = value.parse().ok()?;
    let time = Local.timestamp_opt(seconds, 0).single()?;
    Some(time.format("%Y-%m-%d %H:%M").to_string())
}

fn truncate(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NET: NetworkId = 1;

    fn state() -> State {
        let mut state = State::new();
        state.add_network(NET, "Example", "alice");
        state
    }

    fn feed(state: &mut State, line: &str) -> Vec<Change> {
        let msg = Message::parse(line).unwrap();
        state.handle_event(NET, &NetEvent::Message(msg))
    }

    fn joined(state: &mut State, channel: &str) -> BufferId {
        feed(state, ":srv 001 alice :Welcome to Example");
        feed(state, &format!(":alice!a@host JOIN {channel}"));
        state.find_buffer(NET, channel).unwrap()
    }

    fn lines(changes: &[Change]) -> Vec<(BufferId, &Line)> {
        changes
            .iter()
            .filter_map(|change| match change {
                Change::Line(id, line) => Some((*id, line)),
                _ => None,
            })
            .collect()
    }

    fn nicks(state: &State, id: BufferId) -> Vec<String> {
        let (network, buffer) = state.buffer(id).unwrap();
        network
            .sorted_users(buffer)
            .into_iter()
            .map(|user| format!("{}{}", user.prefixes, user.nick))
            .collect()
    }

    #[test]
    fn welcome_sets_nick_and_status() {
        let mut state = state();
        let changes = feed(&mut state, ":srv 001 alice_ :Welcome to Example alice_");
        let network = state.network(NET).unwrap();
        assert_eq!(network.nick, "alice_");
        assert_eq!(network.status, Status::Connected);
        assert!(changes.contains(&Change::Nick(NET)));
        assert!(changes.contains(&Change::Status(NET)));
        assert_eq!(lines(&changes)[0].1.text, "Welcome to Example alice_");
    }

    #[test]
    fn own_join_opens_channel_and_names_fill_it() {
        let mut state = state();
        feed(&mut state, ":srv 001 alice :Welcome");
        let changes = feed(&mut state, ":alice!ali@example.org JOIN #rust");
        let id = state.find_buffer(NET, "#RUST").unwrap();
        assert!(changes.contains(&Change::Layout(NET)));
        assert!(changes.contains(&Change::SelfJoined {
            network: NET,
            channel: "#rust".into()
        }));
        let (network, buffer) = state.buffer(id).unwrap();
        assert!(buffer.joined);
        assert_eq!(network.userhost.as_deref(), Some("ali@example.org"));

        feed(&mut state, ":srv 353 alice = #rust :@alice +bob carol");
        feed(&mut state, ":srv 353 alice = #rust :@+dave!d@h");
        let changes = feed(&mut state, ":srv 366 alice #rust :End of /NAMES list.");
        assert!(changes.contains(&Change::Users(id)));
        assert_eq!(nicks(&state, id), ["@alice", "@+dave", "+bob", "carol"]);
    }

    #[test]
    fn joins_parts_quits_and_kicks_update_users() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        feed(&mut state, ":srv 353 alice = #rust :alice bob carol");
        feed(&mut state, ":srv 366 alice #rust :End");

        let changes = feed(&mut state, ":dave!d@h JOIN #rust");
        assert_eq!(lines(&changes)[0].1.text, "dave (d@h) joined");
        feed(&mut state, ":bob!b@h PART #rust :see you");
        let changes = feed(&mut state, ":carol!c@h QUIT :Client Quit");
        assert_eq!(lines(&changes)[0].1.text, "carol quit (Client Quit)");
        let changes = feed(&mut state, ":op!o@h KICK #rust dave :behave");
        assert_eq!(lines(&changes)[0].1.text, "dave was kicked by op (behave)");
        assert_eq!(nicks(&state, id), ["alice"]);
    }

    #[test]
    fn user_counts_show_only_their_sentence() {
        let mut state = state();
        let changes = feed(
            &mut state,
            ":srv 265 alice 12 34 :Current local users 12, max 34",
        );
        assert_eq!(lines(&changes)[0].1.text, "Current local users 12, max 34");
        let changes = feed(&mut state, ":srv 251 alice :There are 5 users");
        assert_eq!(lines(&changes)[0].1.text, "There are 5 users");
        let changes = feed(&mut state, ":srv 004 alice srv v1 io biklmnostv bklov");
        assert!(lines(&changes).is_empty(), "004 repeats what 002 says");
    }

    #[test]
    fn networks_with_the_same_name_are_told_apart_by_nickname() {
        let mut state = State::default();
        state.add_network(1, "irc.libera.chat", "bob");
        state.add_network(2, "irc.libera.chat", "bobmainnet");
        state.add_network(3, "RaptorLabs", "bob");
        let label = |state: &State, id| state.network_label(state.network(id).unwrap());
        assert_eq!(label(&state, 1), "irc.libera.chat · bob");
        assert_eq!(label(&state, 2), "irc.libera.chat · bobmainnet");
        assert_eq!(label(&state, 3), "RaptorLabs");
        state.remove_network(2);
        assert_eq!(label(&state, 1), "irc.libera.chat");
    }

    #[test]
    fn logins_are_reported_once_by_account() {
        let mut state = state();
        let changes = feed(
            &mut state,
            ":srv 900 alice alice!a@team/alice alice :You are now logged in as alice",
        );
        assert_eq!(lines(&changes)[0].1.text, "Logged in as alice");
        let changes = feed(&mut state, ":srv 903 alice :SASL authentication successful");
        assert!(lines(&changes).is_empty());
        let changes = feed(&mut state, ":srv 904 alice :SASL authentication failed");
        assert_eq!(
            lines(&changes)[0].1.text,
            "Could not log in to your account: SASL authentication failed"
        );
    }

    #[test]
    fn history_lines_are_marked_and_never_count_as_unread() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        feed(&mut state, ":srv BATCH +h1 chathistory #rust");
        let changes = feed(
            &mut state,
            "@batch=h1;time=2026-12-17T07:00:00.000Z :bob!b@h PRIVMSG #rust :alice, are you there?",
        );
        let line = lines(&changes)[0].1;
        assert!(line.history && line.highlight);
        assert!(!changes.iter().any(|c| matches!(c, Change::Notify { .. })));
        feed(
            &mut state,
            "@batch=h1;time=2026-12-17T07:01:00.000Z :bob!b@h PRIVMSG #rust :\u{1}VERSION\u{1}",
        );
        feed(&mut state, ":srv BATCH -h1");
        let (_, buffer) = state.buffer(id).unwrap();
        assert_eq!((buffer.unread, buffer.highlights), (0, 0));
        assert_eq!(
            buffer.history(10).count(),
            1,
            "old CTCP requests are skipped"
        );

        // After the batch, messages are live again.
        let changes = feed(&mut state, ":bob!b@h PRIVMSG #rust :now live");
        assert!(!lines(&changes)[0].1.history);
    }

    #[test]
    fn history_skips_lines_already_shown() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        feed(
            &mut state,
            "@time=2026-12-17T07:00:00.000Z :bob!b@h PRIVMSG #rust :first",
        );
        feed(&mut state, ":srv BATCH +h2 chathistory #rust");
        let repeat = feed(
            &mut state,
            "@batch=h2;time=2026-12-17T07:00:00.500Z :bob!b@h PRIVMSG #rust :first",
        );
        assert!(lines(&repeat).is_empty());
        let earlier = feed(
            &mut state,
            "@batch=h2;time=2026-12-17T06:59:00.000Z :carol!c@h PRIVMSG #rust :before that",
        );
        assert_eq!(lines(&earlier).len(), 1);
        feed(&mut state, ":srv BATCH -h2");
        // The record used for summaries stays in time order.
        let (_, buffer) = state.buffer(id).unwrap();
        let said: Vec<&str> = buffer.history(10).map(|s| s.text.as_str()).collect();
        assert_eq!(said, ["before that", "first"]);
    }

    #[test]
    fn being_kicked_marks_the_channel_as_left() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        let changes = feed(&mut state, ":op!o@h KICK #rust alice :bye");
        let (_, buffer) = state.buffer(id).unwrap();
        assert!(!buffer.joined);
        assert!(lines(&changes)[0].1.highlight);
    }

    #[test]
    fn nick_changes_rename_users_and_queries() {
        let mut state = state();
        let channel = joined(&mut state, "#rust");
        feed(&mut state, ":srv 353 alice = #rust :alice @bob");
        feed(&mut state, ":srv 366 alice #rust :End");
        feed(&mut state, ":bob!b@h PRIVMSG alice :hi");
        let query = state.find_buffer(NET, "bob").unwrap();

        let changes = feed(&mut state, ":bob!b@h NICK robert");
        assert_eq!(nicks(&state, channel), ["@robert", "alice"]);
        let (_, buffer) = state.buffer(query).unwrap();
        assert_eq!(buffer.name, "robert");
        assert_eq!(lines(&changes).len(), 2);
        assert!(changes.contains(&Change::Layout(NET)));

        let changes = feed(&mut state, ":alice!a@h NICK alicia");
        assert_eq!(state.network(NET).unwrap().nick, "alicia");
        assert!(changes.contains(&Change::Nick(NET)));
        assert_eq!(lines(&changes)[0].1.text, "You are now known as alicia");
    }

    #[test]
    fn modes_update_prefixes() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        feed(&mut state, ":srv 353 alice = #rust :alice bob");
        feed(&mut state, ":srv 366 alice #rust :End");
        let changes = feed(&mut state, ":op!o@h MODE #rust +ov-v bob bob bob");
        assert_eq!(nicks(&state, id), ["@bob", "alice"]);
        assert_eq!(lines(&changes)[0].1.text, "op sets mode +ov-v bob bob bob");
    }

    #[test]
    fn channel_messages_highlight_mentions() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        let changes = feed(&mut state, ":bob!b@h PRIVMSG #rust :hello world");
        let (buffer, line) = lines(&changes)[0];
        assert_eq!(buffer, id);
        assert_eq!(line.kind, LineKind::Message);
        assert_eq!(line.nick.as_deref(), Some("bob"));
        assert!(!line.highlight);

        let changes = feed(&mut state, ":bob!b@h PRIVMSG #rust :\u{2}Alice\u{2}: ping");
        assert!(lines(&changes)[0].1.highlight);
        assert!(changes.iter().any(|change| matches!(
            change,
            Change::Notify { title, body, .. } if title == "bob in #rust" && body == "Alice: ping"
        )));
        let (_, buffer) = state.buffer(id).unwrap();
        assert_eq!((buffer.unread, buffer.highlights), (2, 1));
        assert_eq!(buffer.recent_speakers().collect::<Vec<_>>(), ["bob"]);
    }

    #[test]
    fn keeps_spoken_history_for_summaries() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        feed(&mut state, ":bob!b@h PRIVMSG #rust :\u{2}hello\u{2} all");
        feed(&mut state, ":carol!c@h JOIN #rust");
        feed(
            &mut state,
            ":carol!c@h PRIVMSG #rust :\u{1}ACTION waves\u{1}",
        );
        state.own_message(NET, "#rust", "hi bob", LineKind::Message);
        let (_, buffer) = state.buffer(id).unwrap();
        let history: Vec<(&str, &str)> = buffer
            .history(10)
            .map(|spoken| (spoken.nick.as_str(), spoken.text.as_str()))
            .collect();
        assert_eq!(
            history,
            [
                ("bob", "hello all"),
                ("carol", "* waves"),
                ("alice", "hi bob")
            ]
        );
        assert_eq!(buffer.history(1).count(), 1);
        assert_eq!(buffer.last_from_others().unwrap().nick, "carol");
    }

    #[test]
    fn active_focused_buffer_stays_read() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        feed(&mut state, ":bob!b@h PRIVMSG #rust :one");
        let changes = state.set_view(Some(id), true);
        assert_eq!(changes, [Change::Activity(id)]);
        let changes = feed(&mut state, ":bob!b@h PRIVMSG #rust :alice: two");
        assert!(
            !changes
                .iter()
                .any(|change| matches!(change, Change::Notify { .. }))
        );
        let (_, buffer) = state.buffer(id).unwrap();
        assert_eq!((buffer.unread, buffer.highlights), (0, 0));
    }

    #[test]
    fn private_messages_open_queries_and_notify() {
        let mut state = state();
        feed(&mut state, ":srv 001 alice :Welcome");
        let changes = feed(&mut state, ":bob!b@h PRIVMSG alice :psst");
        let id = state.find_buffer(NET, "bob").unwrap();
        assert!(changes.contains(&Change::Layout(NET)));
        assert!(changes.contains(&Change::Notify {
            buffer: id,
            title: "bob".into(),
            body: "psst".into()
        }));
        let (_, buffer) = state.buffer(id).unwrap();
        assert_eq!(buffer.kind, BufferKind::Query);
        assert_eq!(buffer.highlights, 1);
    }

    #[test]
    fn actions_and_ctcp() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        let changes = feed(&mut state, ":bob!b@h PRIVMSG #rust :\u{1}ACTION waves\u{1}");
        let (buffer, line) = lines(&changes)[0];
        assert_eq!(
            (buffer, line.kind, line.text.as_str()),
            (id, LineKind::Action, "waves")
        );

        let changes = feed(&mut state, ":bob!b@h PRIVMSG alice :\u{1}VERSION\u{1}");
        let (buffer, line) = lines(&changes)[0];
        assert_eq!(buffer, state.network(NET).unwrap().server_buffer().id);
        assert_eq!(line.text, "bob sent a CTCP VERSION request");
        assert!(state.find_buffer(NET, "bob").is_none());
    }

    #[test]
    fn server_notices_go_to_the_server_buffer() {
        let mut state = state();
        let server = state.network(NET).unwrap().server_buffer().id;
        let changes = feed(
            &mut state,
            ":irc.example.net NOTICE * :*** Looking up your hostname",
        );
        assert_eq!(lines(&changes)[0].0, server);
        let changes = feed(
            &mut state,
            ":NickServ!s@services NOTICE alice :Identify first",
        );
        assert_eq!(lines(&changes)[0].0, server);
    }

    #[test]
    fn services_notices_follow_the_user_once_registered() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        state.set_view(Some(id), true);
        let changes = feed(
            &mut state,
            ":NickServ!s@services NOTICE alice :You are now identified",
        );
        assert_eq!(lines(&changes)[0].0, id);
    }

    #[test]
    fn topic_replies_and_changes() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        let changes = feed(&mut state, ":srv 332 alice #rust :Rust programming");
        assert!(changes.contains(&Change::Topic(id)));
        assert_eq!(
            state.buffer(id).unwrap().1.topic.as_deref(),
            Some("Rust programming")
        );
        let changes = feed(&mut state, ":srv 333 alice #rust bob!b@h 1700000000");
        assert!(
            lines(&changes)[0]
                .1
                .text
                .starts_with("Topic set by bob on ")
        );
        feed(&mut state, ":bob!b@h TOPIC #rust :");
        assert_eq!(state.buffer(id).unwrap().1.topic, None);
    }

    #[test]
    fn errors_go_where_they_belong() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        let server = state.network(NET).unwrap().server_buffer().id;
        let changes = feed(&mut state, ":srv 404 alice #rust :Cannot send to channel");
        assert_eq!(lines(&changes)[0].0, id);
        assert_eq!(lines(&changes)[0].1.text, "#rust Cannot send to channel");
        let changes = feed(&mut state, ":srv 401 alice nobody :No such nick");
        assert_eq!(lines(&changes)[0].0, server);
    }

    #[test]
    fn isupport_changes_casemapping_and_prefixes() {
        let mut state = state();
        feed(
            &mut state,
            ":srv 005 alice PREFIX=(qov)~@+ CASEMAPPING=ascii :are supported",
        );
        let network = state.network(NET).unwrap();
        assert_eq!(network.isupport.prefixes.len(), 3);
        assert_eq!(network.casemapping(), CaseMapping::Ascii);
    }

    #[test]
    fn disconnect_clears_channels_and_reports_once() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        feed(&mut state, ":srv 353 alice = #rust :alice bob");
        feed(&mut state, ":srv 366 alice #rust :End");
        let event = NetEvent::Disconnected {
            reason: "Ping timeout".into(),
            reconnect_in: Some(Duration::from_secs(4)),
        };
        let changes = state.handle_event(NET, &event);
        assert_eq!(lines(&changes).len(), 2);
        assert_eq!(
            lines(&changes)[0].1.text,
            "Ping timeout. Reconnecting in 4 s…"
        );
        let (network, buffer) = state.buffer(id).unwrap();
        assert!(!buffer.joined && buffer.user_count() == 0);
        assert_eq!(network.status, Status::Waiting(4));

        let changes = state.handle_event(NET, &event);
        assert_eq!(lines(&changes).len(), 1);
    }

    #[test]
    fn the_closing_reason_is_shown_once() {
        let mut state = state();
        joined(&mut state, "#rust");
        let changes = feed(&mut state, "ERROR :Closing Link: host (Quit)");
        assert!(lines(&changes).is_empty());
        let event = NetEvent::Disconnected {
            reason: "Server closed the connection: Closing Link: host (Quit)".into(),
            reconnect_in: Some(Duration::from_secs(2)),
        };
        let changes = state.handle_event(NET, &event);
        let server = state.network(NET).unwrap().server_buffer().id;
        let shown: Vec<_> = lines(&changes)
            .into_iter()
            .filter(|(id, _)| *id == server)
            .collect();
        assert_eq!(shown.len(), 1);
        assert_eq!(
            shown[0].1.text,
            "Server closed the connection: Closing Link: host (Quit). Reconnecting in 2 s…"
        );
    }

    #[test]
    fn a_refused_login_stops_and_says_what_to_do() {
        let mut state = state();
        feed(
            &mut state,
            "FAIL * ACCOUNT_REQUIRED :This network is for members.",
        );
        let changes = state.handle_event(NET, &NetEvent::Refused(Refusal::AccountRequired));
        let network = state.network(NET).unwrap();
        assert_eq!(network.status, Status::Refused(Refusal::AccountRequired));
        assert!(network.status.is_stopped());
        assert_eq!(network.status.describe(), "Login needed");
        assert!(changes.contains(&Change::Status(NET)));
        let shown = lines(&changes);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, network.server_buffer().id);
        assert_eq!(
            shown[0].1.text,
            "Not connected. Log in to your account to use this network."
        );

        // While stopped, a new nickname from the settings applies at once.
        let changes = state.update_network(NET, "Example", "alice2");
        assert!(changes.contains(&Change::Nick(NET)));
        assert_eq!(state.network(NET).unwrap().nick, "alice2");
    }

    #[test]
    fn own_messages_are_echoed_in_the_right_buffer() {
        let mut state = state();
        let id = joined(&mut state, "#rust");
        let changes = state.own_message(NET, "#rust", "hello", LineKind::Message);
        let (buffer, line) = lines(&changes)[0];
        assert_eq!(buffer, id);
        assert!(line.from_self);
        assert_eq!(line.nick.as_deref(), Some("alice"));

        let changes = state.own_message(NET, "carol", "hi", LineKind::Message);
        assert!(changes.contains(&Change::Layout(NET)));
        assert!(state.find_buffer(NET, "carol").is_some());

        let changes = state.own_message(NET, "#elsewhere", "hey", LineKind::Message);
        assert_eq!(lines(&changes)[0].1.text, "→ #elsewhere: hey");
    }

    #[test]
    fn queries_open_and_close() {
        let mut state = state();
        let (id, changes) = state.open_query(NET, "bob");
        let id = id.unwrap();
        assert!(changes.contains(&Change::Layout(NET)));
        let (again, changes) = state.open_query(NET, "BOB");
        assert_eq!(again, Some(id));
        assert!(changes.is_empty());
        assert_eq!(state.open_query(NET, "#chan").0, None);
        assert_eq!(
            state.close_buffer(id),
            [Change::BufferRemoved(id), Change::Layout(NET)]
        );
        let server = state.network(NET).unwrap().server_buffer().id;
        assert!(state.close_buffer(server).is_empty());
    }

    #[test]
    fn detects_whole_word_mentions() {
        let cm = CaseMapping::Rfc1459;
        assert!(mentions("alice: hi", "Alice", cm));
        assert!(mentions("hey ALICE!", "alice", cm));
        assert!(mentions("[away] alice[afk] there", "alice[afk]", cm));
        assert!(!mentions("malice aforethought", "alice", cm));
        assert!(!mentions("alice_ is not me", "alice", cm));
        assert!(!mentions("anything", "", cm));
        assert!(mentions("čao alice", "alice", cm));
    }

    #[test]
    fn colour_slots_are_stable_and_case_insensitive() {
        assert_eq!(nick_color_index("Alice", 16), nick_color_index("alice", 16));
        assert!(nick_color_index("bob", 16) < 16);
        assert_eq!(nick_color_index("x", 0), 0);
    }

    #[test]
    fn formats_durations() {
        assert_eq!(human_duration(Duration::from_secs(45)), "45 s");
        assert_eq!(human_duration(Duration::from_secs(120)), "2 min");
        assert_eq!(human_duration(Duration::from_secs(200)), "3 min 20 s");
        assert_eq!(human_duration(Duration::from_secs(7200)), "2 h");
        assert_eq!(human_duration(Duration::from_secs(7500)), "2 h 5 min");
    }

    #[test]
    fn truncates_by_characters() {
        assert_eq!(truncate("čćžšđ", 3), "čćž…");
        assert_eq!(truncate("short", 10), "short");
    }
}
