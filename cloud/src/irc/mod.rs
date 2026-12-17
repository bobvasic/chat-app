//! The Chat App network: an IRC server as a state machine without I/O.
//!
//! The runtime feeds it lines from clients and connection events, and
//! carries out what it asks for: lines to send and connections to close.
//! It also reports which connections and channels changed, so the runtime
//! can save them; the server can then sleep between messages and be
//! rebuilt from those records when it wakes.

pub mod accounts;
mod commands;
pub mod history;
pub mod state;
pub mod text;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use irc_proto::{Message, Source, Tag};
use serde::{Deserialize, Serialize};

pub use accounts::{Account, Accounts, NoAccounts};
pub use history::{Entry, History, MemoryHistory, Ref, Selector};
pub use state::{Ban, Cap, Channel, Conn, ConnId, Member};
use text::{fold, iso_time};

/// A client that hasn't finished registering by then is dropped.
const REGISTRATION_TIMEOUT_MS: i64 = 60_000;
/// After this much silence the server checks that the client is still there...
const PING_AFTER_MS: i64 = 150_000;
/// ...and after this much it gives up on the connection.
const PING_TIMEOUT_MS: i64 = 300_000;
/// Flood control: a client may send this many lines at once...
const FLOOD_BURST: f64 = 25.0;
/// ...and then this many per second.
const FLOOD_PER_SECOND: f64 = 4.0;
/// Longest line without its tags (the WebSocket framing replaces CR LF).
const MAX_LINE: usize = 510;
/// Longest tag section a client may send.
const MAX_CLIENT_TAGS: usize = 4094;
/// Channels nobody joins for this long are forgotten.
const CHANNEL_MEMORY_MS: i64 = 30 * 86_400_000;
/// How often old history is deleted.
const PRUNE_INTERVAL_MS: i64 = 3_600_000;
/// A connection that fails to log in this many times is closed.
const MAX_LOGIN_FAILURES: u8 = 3;
/// Most sessions one account can have at once, each with its own nickname.
const MAX_SESSIONS: usize = 9;

/// What the operator decides about the network.
#[derive(Debug, Clone)]
pub struct Config {
    /// The server's name in messages, normally its host name.
    pub server_name: String,
    /// The network name, without spaces.
    pub network_name: String,
    pub version: String,
    /// When the network started, in words, for RPL_CREATED.
    pub created: String,
    pub motd: Vec<String>,
    /// Required from every client with PASS, when set.
    pub password: Option<String>,
    /// OPER name and password, when operators are enabled.
    pub oper: Option<(String, String)>,
    /// Most connections allowed from one address.
    pub max_per_address: usize,
    /// Channels that always exist, with their default topics.
    pub permanent_channels: Vec<(String, String)>,
    /// How long channel history is kept.
    pub history_days: i64,
    /// Only members can connect: clients log in to an account with SASL
    /// PLAIN, or with `PASS account:key`.
    pub members_only: bool,
    /// Members' host, before their account name: `<member_host>/<account>`.
    pub member_host: String,
}

/// Work for the runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Send one line, without CR LF.
    Send(ConnId, String),
    /// Close the connection after the lines before it.
    Close(ConnId),
}

/// What changed since the runtime last saved.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dirty {
    /// Connections to save; skip any that no longer exist.
    pub conns: Vec<ConnId>,
    /// Folded channel names to save, or delete when they no longer exist.
    pub channels: Vec<String>,
    /// The peak user count changed.
    pub meta: bool,
}

/// Counts for the owner's dashboard.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub users: usize,
    pub unregistered: usize,
    pub invisible: usize,
    pub opers: usize,
    pub channels: usize,
    pub max_users: usize,
}

/// One active channel, for the owner's dashboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelSummary {
    pub name: String,
    pub users: usize,
    pub topic: String,
    pub secret: bool,
}

/// Everything the owner's dashboard shows about the network.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub stats: Stats,
    pub channels: Vec<ChannelSummary>,
    /// Channel messages in the last 24 hours.
    pub messages_day: u64,
    /// Channel messages kept as history.
    pub messages_stored: u64,
    pub storage_bytes: u64,
    /// Only members can connect.
    #[serde(default)]
    pub members_only: bool,
    #[serde(default)]
    pub members: Vec<MemberSummary>,
}

/// One member account, for the owner's dashboard.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberSummary {
    pub name: String,
    pub oper: bool,
    /// Seconds since 1970.
    pub created: i64,
    /// Seconds since 1970 of the last login, if any.
    pub last_login: Option<i64>,
    /// Connections logged in right now.
    pub sessions: usize,
}

/// A message on its way to several clients. Each client gets the tags its
/// capabilities allow; the four possible lines are built once each.
struct Outbound {
    msg: Message,
    time: i64,
    msgid: Option<String>,
    client_tags: Vec<Tag>,
    lines: [Option<String>; 4],
}

impl Outbound {
    fn new(msg: Message, time: i64) -> Self {
        Self {
            msg,
            time,
            msgid: None,
            client_tags: Vec::new(),
            lines: Default::default(),
        }
    }

    fn line(&mut self, conn: &Conn) -> String {
        let with_time = conn.has(Cap::ServerTime);
        let with_tags = conn.has(Cap::MessageTags);
        let slot = usize::from(with_time) | usize::from(with_tags) << 1;
        if let Some(line) = &self.lines[slot] {
            return line.clone();
        }
        let mut msg = self.msg.clone();
        if with_time {
            msg.tags.push(tag("time", &iso_time(self.time)));
        }
        if with_tags {
            if let Some(id) = &self.msgid {
                msg.tags.push(tag("msgid", id));
            }
            msg.tags.extend(self.client_tags.iter().cloned());
        }
        let line = encode(&msg);
        self.lines[slot] = Some(line.clone());
        line
    }
}

/// Writes a message the way servers conventionally do: free text such as
/// message bodies, reasons and numeric descriptions always goes in a
/// trailing parameter, which some clients expect.
fn encode(msg: &Message) -> String {
    let free_text = match (msg.command.as_str(), msg.params.len()) {
        ("PART", 2)
        | ("JOIN", 3)
        | ("PRIVMSG" | "NOTICE" | "TOPIC", 2)
        | ("KICK", 3)
        | ("QUIT" | "AWAY" | "SETNAME" | "ERROR", 1)
        | ("CAP", 3)
        | ("FAIL", _) => true,
        ("004" | "221" | "324" | "329" | "333" | "341" | "367", _) => false,
        (code, _) => code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()),
    };
    if free_text {
        msg.to_wire_trailing()
    } else {
        msg.to_wire()
    }
}

fn tag(key: &str, value: &str) -> Tag {
    Tag {
        key: key.to_string(),
        value: Some(value.to_string()),
    }
}

/// The whole network: every connection and channel, and the history store.
pub struct Network {
    config: Config,
    conns: BTreeMap<ConnId, Conn>,
    /// Folded nickname to connection, for every client that chose a nickname.
    nicks: HashMap<String, ConnId>,
    /// Folded name to channel.
    channels: BTreeMap<String, Channel>,
    history: Box<dyn History>,
    accounts: Box<dyn Accounts>,
    actions: Vec<Action>,
    dirty_conns: BTreeSet<ConnId>,
    dirty_channels: BTreeSet<String>,
    dirty_meta: bool,
    max_users: usize,
    /// Milliseconds since 1970, as of the event being handled.
    now: i64,
    /// Makes message ids unique: a random value per instance, then a counter.
    salt: u32,
    seq: u64,
    last_prune: i64,
}

impl Network {
    pub fn new(config: Config, history: Box<dyn History>, now: i64) -> Self {
        Self::restore(config, history, Vec::new(), Vec::new(), 0, now)
    }

    /// Rebuilds the network from saved records. Channel members whose
    /// connection is gone are dropped.
    pub fn restore(
        config: Config,
        history: Box<dyn History>,
        conns: Vec<Conn>,
        channels: Vec<Channel>,
        max_users: usize,
        now: i64,
    ) -> Self {
        let mut network = Self {
            config,
            conns: BTreeMap::new(),
            nicks: HashMap::new(),
            channels: BTreeMap::new(),
            history,
            accounts: Box::new(NoAccounts),
            actions: Vec::new(),
            dirty_conns: BTreeSet::new(),
            dirty_channels: BTreeSet::new(),
            dirty_meta: false,
            max_users,
            now,
            salt: 0,
            seq: 0,
            last_prune: 0,
        };
        for conn in conns {
            if !conn.nick.is_empty() {
                network.nicks.insert(fold(&conn.nick), conn.id);
            }
            network.conns.insert(conn.id, conn);
        }
        for mut channel in channels {
            let key = fold(&channel.name);
            let before = channel.members.len();
            channel
                .members
                .retain(|id, _| network.conns.contains_key(id));
            if channel.members.len() != before {
                network.dirty_channels.insert(key.clone());
            }
            network.channels.insert(key, channel);
        }
        for (name, topic) in network.config.permanent_channels.clone() {
            let key = fold(&name);
            let channel = network.channels.entry(key.clone()).or_insert_with(|| {
                let mut channel = Channel::new(&name, now);
                channel.topic = topic;
                channel.topic_by = network.config.server_name.clone();
                channel.topic_at = now / 1000;
                channel
            });
            if !channel.permanent {
                channel.permanent = true;
                network.dirty_channels.insert(key);
            }
        }
        network
    }

    /// Sets the per-instance part of message ids. Use a random value.
    pub fn set_salt(&mut self, salt: u32) {
        self.salt = salt;
    }

    /// Where member accounts are checked, for networks with members.
    pub fn set_accounts(&mut self, accounts: Box<dyn Accounts>) {
        self.accounts = accounts;
    }

    /// Whether the server offers a capability on this network.
    fn offers(&self, cap: Cap) -> bool {
        cap != Cap::Sasl || self.config.members_only
    }

    /// Logged-in connections per account.
    pub fn sessions(&self) -> BTreeMap<String, usize> {
        let mut sessions = BTreeMap::new();
        for conn in self.conns.values() {
            if let Some(account) = &conn.account {
                *sessions.entry(account.clone()).or_insert(0) += 1;
            }
        }
        sessions
    }

    /// Disconnects every session of an account, after the owner removed it
    /// or gave it a new key.
    pub fn drop_account(&mut self, name: &str, reason: &str, now: i64) {
        self.now = now;
        let ids: Vec<ConnId> = self
            .conns
            .values()
            .filter(|c| c.account.as_deref() == Some(name))
            .map(|c| c.id)
            .collect();
        for id in ids {
            self.remove_conn(id, reason, true);
        }
    }

    /// Gives or takes operator status from an account's sessions.
    pub fn set_account_oper(&mut self, name: &str, oper: bool, now: i64) {
        self.now = now;
        let ids: Vec<ConnId> = self
            .conns
            .values()
            .filter(|c| c.account.as_deref() == Some(name) && c.oper != oper)
            .map(|c| c.id)
            .collect();
        for id in ids {
            let Some(conn) = self.conns.get_mut(&id) else {
                continue;
            };
            conn.oper = oper;
            let conn = conn.clone();
            self.dirty_conns.insert(id);
            if conn.registered {
                let change = if oper { "+o" } else { "-o" };
                let mode = Self::user_msg(&conn, "MODE", vec![conn.nick.clone(), change.into()]);
                self.send(id, &mode);
            }
        }
    }

    pub fn conn(&self, id: ConnId) -> Option<&Conn> {
        self.conns.get(&id)
    }

    pub fn conn_ids(&self) -> Vec<ConnId> {
        self.conns.keys().copied().collect()
    }

    /// The channel stored under this folded name.
    pub fn channel(&self, key: &str) -> Option<&Channel> {
        self.channels.get(key)
    }

    pub fn max_users(&self) -> usize {
        self.max_users
    }

    pub fn has_connections(&self) -> bool {
        !self.conns.is_empty()
    }

    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    pub fn take_dirty(&mut self) -> Dirty {
        Dirty {
            conns: std::mem::take(&mut self.dirty_conns).into_iter().collect(),
            channels: std::mem::take(&mut self.dirty_channels)
                .into_iter()
                .collect(),
            meta: std::mem::take(&mut self.dirty_meta),
        }
    }

    pub fn stats(&self) -> Stats {
        let registered = self.conns.values().filter(|c| c.registered);
        Stats {
            users: registered.clone().count(),
            unregistered: self.conns.values().filter(|c| !c.registered).count(),
            invisible: registered.clone().filter(|c| c.invisible).count(),
            opers: registered.filter(|c| c.oper).count(),
            channels: self
                .channels
                .values()
                .filter(|c| !c.members.is_empty())
                .count(),
            max_users: self.max_users,
        }
    }

    /// Channels with people in them, busiest first.
    pub fn channel_summaries(&self) -> Vec<ChannelSummary> {
        let mut list: Vec<ChannelSummary> = self
            .channels
            .values()
            .filter(|c| !c.members.is_empty() || c.permanent)
            .map(|c| ChannelSummary {
                name: c.name.clone(),
                users: c.members.len(),
                topic: c.topic.clone(),
                secret: c.secret,
            })
            .collect();
        list.sort_by(|a, b| b.users.cmp(&a.users).then_with(|| a.name.cmp(&b.name)));
        list
    }

    /// A client connected from the address cloaked as `host`.
    pub fn connect(&mut self, id: ConnId, host: &str, binary: bool, now: i64) {
        self.now = now;
        let from_same_address = self.conns.values().filter(|c| c.host == host).count();
        self.conns.insert(
            id,
            Conn {
                id,
                host: host.to_string(),
                binary,
                password_ok: self.config.password.is_none(),
                connected_at: now,
                idle_since: now,
                seen: now,
                tokens: FLOOD_BURST,
                tokens_at: now,
                ..Conn::default()
            },
        );
        self.dirty_conns.insert(id);
        if from_same_address >= self.config.max_per_address {
            self.remove_conn(id, "Too many connections from your address", true);
        }
    }

    /// The client's socket closed without a QUIT.
    pub fn disconnect(&mut self, id: ConnId, reason: &str, now: i64) {
        self.now = now;
        self.remove_conn(id, reason, false);
    }

    /// One line from a client, without CR LF.
    pub fn handle_line(&mut self, id: ConnId, line: &str, now: i64) {
        self.now = now;
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        // Save the time now and then, so a sleeping server doesn't mistake
        // an active client for a silent one.
        if now - conn.seen > 30_000 || conn.pinged {
            self.dirty_conns.insert(id);
        }
        conn.seen = now;
        conn.pinged = false;
        if !conn.oper {
            let elapsed = (now - conn.tokens_at).max(0) as f64 / 1000.0;
            conn.tokens = (conn.tokens + elapsed * FLOOD_PER_SECOND).min(FLOOD_BURST);
            conn.tokens_at = now;
            if conn.tokens < 1.0 {
                self.remove_conn(id, "Excess Flood", true);
                return;
            }
            conn.tokens -= 1.0;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let (tags, body) = match line.strip_prefix('@') {
            Some(rest) => rest.split_once(' ').unwrap_or((rest, "")),
            None => ("", line),
        };
        if tags.len() > MAX_CLIENT_TAGS || body.len() > MAX_LINE {
            self.numeric(id, "417", &["Input line was too long"]);
            return;
        }
        if let Ok(msg) = Message::parse(line) {
            self.dispatch(id, msg);
        }
    }

    /// Periodic work: keep-alive pings, timeouts, forgetting idle channels
    /// and old history.
    pub fn tick(&mut self, now: i64) {
        self.now = now;
        for id in self.conn_ids() {
            let conn = &self.conns[&id];
            let silent = now - conn.seen;
            if !conn.registered && now - conn.connected_at > REGISTRATION_TIMEOUT_MS {
                self.remove_conn(id, "Registration timed out", true);
            } else if silent > PING_TIMEOUT_MS {
                let reason = format!("Ping timeout: {} seconds", silent / 1000);
                self.remove_conn(id, &reason, true);
            } else if silent > PING_AFTER_MS && !conn.pinged {
                let ping = Message::new("PING", &[&self.config.server_name]).to_wire();
                self.actions.push(Action::Send(id, ping));
                if let Some(conn) = self.conns.get_mut(&id) {
                    conn.pinged = true;
                }
                self.dirty_conns.insert(id);
            }
        }
        let forgotten: Vec<String> = self
            .channels
            .iter()
            .filter(|(_, c)| {
                !c.permanent && c.members.is_empty() && now - c.last_active > CHANNEL_MEMORY_MS
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in forgotten {
            self.channels.remove(&key);
            self.dirty_channels.insert(key);
        }
        if now - self.last_prune >= PRUNE_INTERVAL_MS {
            self.last_prune = now;
            self.history
                .prune(now - self.config.history_days * 86_400_000);
        }
    }

    fn dispatch(&mut self, id: ConnId, msg: Message) {
        let registered = self.conns.get(&id).is_some_and(|c| c.registered);
        match msg.command.as_str() {
            "CAP" => self.cmd_cap(id, &msg),
            "PASS" => self.cmd_pass(id, &msg),
            "NICK" => self.cmd_nick(id, &msg),
            "USER" => self.cmd_user(id, &msg),
            "PING" => self.cmd_ping(id, &msg),
            "PONG" => {}
            "AUTHENTICATE" => self.cmd_authenticate(id, &msg),
            "QUIT" => {
                let reason = match msg.param(0) {
                    Some(text) if !text.is_empty() => {
                        format!("Quit: {}", text::truncate(text, 200))
                    }
                    _ => "Client Quit".to_string(),
                };
                self.remove_conn(id, &reason, true);
            }
            _ if !registered => self.numeric(id, "451", &["You have not registered"]),
            "JOIN" => self.cmd_join(id, &msg),
            "PART" => self.cmd_part(id, &msg),
            "PRIVMSG" | "NOTICE" | "TAGMSG" => self.cmd_message(id, &msg),
            "TOPIC" => self.cmd_topic(id, &msg),
            "NAMES" => self.cmd_names(id, &msg),
            "LIST" => self.cmd_list(id, &msg),
            "WHO" => self.cmd_who(id, &msg),
            "WHOIS" => self.cmd_whois(id, &msg),
            "WHOWAS" => self.cmd_whowas(id, &msg),
            "MODE" => self.cmd_mode(id, &msg),
            "KICK" => self.cmd_kick(id, &msg),
            "INVITE" => self.cmd_invite(id, &msg),
            "AWAY" => self.cmd_away(id, &msg),
            "ISON" => self.cmd_ison(id, &msg),
            "USERHOST" => self.cmd_userhost(id, &msg),
            "SETNAME" => self.cmd_setname(id, &msg),
            "MOTD" => self.send_motd(id),
            "LUSERS" => self.send_lusers(id),
            "VERSION" => self.cmd_version(id),
            "TIME" => self.cmd_time(id),
            "OPER" => self.cmd_oper(id, &msg),
            "KILL" => self.cmd_kill(id, &msg),
            "CHATHISTORY" => self.cmd_chathistory(id, &msg),
            other => {
                let other = other.to_string();
                self.numeric(id, "421", &[&other, "Unknown command"]);
            }
        }
    }

    // ---- Sending -------------------------------------------------------

    fn server_source(&self) -> Source {
        Source {
            nick: self.config.server_name.clone(),
            user: None,
            host: None,
        }
    }

    fn user_source(conn: &Conn) -> Source {
        Source {
            nick: conn.name().to_string(),
            user: Some(conn.user.clone()),
            host: Some(conn.host.clone()),
        }
    }

    /// A message from the server: `:server COMMAND params…`.
    fn server_msg(&self, command: &str, params: Vec<String>) -> Message {
        Message {
            tags: Vec::new(),
            source: Some(self.server_source()),
            command: command.to_string(),
            params,
        }
    }

    /// A message from a user: `:nick!user@host COMMAND params…`.
    fn user_msg(conn: &Conn, command: &str, params: Vec<String>) -> Message {
        Message {
            tags: Vec::new(),
            source: Some(Self::user_source(conn)),
            command: command.to_string(),
            params,
        }
    }

    fn send(&mut self, id: ConnId, msg: &Message) {
        self.actions.push(Action::Send(id, encode(msg)));
    }

    /// A numeric reply, addressed to the client's nickname.
    fn numeric(&mut self, id: ConnId, code: &str, params: &[&str]) {
        let Some(conn) = self.conns.get(&id) else {
            return;
        };
        let mut all = Vec::with_capacity(params.len() + 1);
        all.push(conn.name().to_string());
        all.extend(params.iter().map(|p| (*p).to_string()));
        let msg = self.server_msg(code, all);
        self.send(id, &msg);
    }

    /// A standard reply: `FAIL command code [context…] :description`.
    fn fail(&mut self, id: ConnId, command: &str, code: &str, context: &[&str], description: &str) {
        let mut params = vec![command.to_string(), code.to_string()];
        params.extend(context.iter().map(|c| (*c).to_string()));
        params.push(description.to_string());
        let msg = self.server_msg("FAIL", params);
        self.send(id, &msg);
    }

    fn deliver(&mut self, to: ConnId, out: &mut Outbound) {
        if let Some(conn) = self.conns.get(&to) {
            let line = out.line(conn);
            self.actions.push(Action::Send(to, line));
        }
    }

    /// Everyone who shares at least one channel with `id`, without `id`.
    fn peers(&self, id: ConnId) -> Vec<ConnId> {
        let mut peers = BTreeSet::new();
        for channel in self.channels.values() {
            if channel.members.contains_key(&id) {
                peers.extend(channel.members.keys().copied());
            }
        }
        peers.remove(&id);
        peers.into_iter().collect()
    }

    fn members(&self, key: &str) -> Vec<ConnId> {
        self.channels
            .get(key)
            .map(|c| c.members.keys().copied().collect())
            .unwrap_or_default()
    }

    fn next_msgid(&mut self) -> String {
        self.seq += 1;
        format!("{:x}{:08x}{:x}", self.now, self.salt, self.seq)
    }

    // ---- Connection lifecycle -----------------------------------------

    /// Ends a connection: tells everyone who shares a channel, forgets the
    /// client, and with `close` sends ERROR and closes the socket.
    fn remove_conn(&mut self, id: ConnId, reason: &str, close: bool) {
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        if conn.registered {
            let mut out = Outbound::new(
                Self::user_msg(&conn, "QUIT", vec![reason.to_string()]),
                self.now,
            );
            for peer in self.peers(id) {
                self.deliver(peer, &mut out);
            }
        }
        if close {
            let error = Message::new(
                "ERROR",
                &[&format!("Closing Link: {} ({reason})", conn.host)],
            );
            self.send(id, &error);
            self.actions.push(Action::Close(id));
        }
        for (key, channel) in &mut self.channels {
            if channel.members.remove(&id).is_some() {
                channel.last_active = self.now;
                self.dirty_channels.insert(key.clone());
            }
        }
        let key = fold(&conn.nick);
        if self.nicks.get(&key) == Some(&id) {
            self.nicks.remove(&key);
        }
        self.conns.remove(&id);
        self.dirty_conns.remove(&id);
    }

    fn try_register(&mut self, id: ConnId) {
        let Some(conn) = self.conns.get(&id) else {
            return;
        };
        if conn.registered || conn.nick.is_empty() || conn.user.is_empty() || conn.cap_negotiating {
            return;
        }
        if !conn.password_ok {
            self.numeric(id, "464", &["Password incorrect"]);
            self.remove_conn(id, "Bad password", true);
            return;
        }
        if self.config.members_only && !self.assign_member_nick(id) {
            return;
        }
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.registered = true;
        }
        self.dirty_conns.insert(id);
        let users = self.conns.values().filter(|c| c.registered).count();
        if users > self.max_users {
            self.max_users = users;
            self.dirty_meta = true;
        }
        self.welcome(id);
    }

    /// On members-only networks a client registers once it has logged in,
    /// with a nickname its account owns: the one it asked for if it may use
    /// it, otherwise the account name, or `<account>_2` and so on when the
    /// account is already connected. Returns whether registration goes on.
    fn assign_member_nick(&mut self, id: ConnId) -> bool {
        let Some(conn) = self.conns.get(&id).cloned() else {
            return false;
        };
        let Some(account) = conn.account.clone() else {
            self.fail(
                id,
                "*",
                "ACCOUNT_REQUIRED",
                &[],
                "This network is for members. Log in with your account name and access key.",
            );
            self.remove_conn(id, "Members only", true);
            return false;
        };
        let wanted = accounts::owns_nick(&account, &conn.nick).then(|| conn.nick.clone());
        let fallbacks = std::iter::once(account.clone())
            .chain((2..=MAX_SESSIONS).map(|n| format!("{account}_{n}")));
        let free = wanted.into_iter().chain(fallbacks).find(|nick| {
            self.nicks
                .get(&fold(nick))
                .is_none_or(|holder| *holder == id)
        });
        let Some(nick) = free else {
            self.remove_conn(id, "Too many connections to this account", true);
            return false;
        };
        if nick != conn.nick {
            // Tell the client before the welcome, which names it too.
            let change = Self::user_msg(&conn, "NICK", vec![nick.clone()]);
            self.send(id, &change);
        }
        self.nicks.insert(fold(&nick), id);
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.nick = nick;
        }
        true
    }

    fn welcome(&mut self, id: ConnId) {
        let Some(conn) = self.conns.get(&id) else {
            return;
        };
        let (mask, nick) = (conn.mask(), conn.nick.clone());
        let config = self.config.clone();
        self.numeric(
            id,
            "001",
            &[&format!(
                "Welcome to the {} network, {mask}",
                config.network_name
            )],
        );
        self.numeric(
            id,
            "002",
            &[&format!(
                "Your host is {}, running version {}",
                config.server_name, config.version
            )],
        );
        self.numeric(
            id,
            "003",
            &[&format!("This server was created {}", config.created)],
        );
        self.numeric(
            id,
            "004",
            &[
                &config.server_name,
                &config.version,
                "io",
                "biklmnostv",
                "bklov",
            ],
        );
        self.send_isupport(id);
        self.send_lusers(id);
        self.send_motd(id);
        // Operator accounts are operators from the start; say so.
        if let Some(conn) = self.conns.get(&id).filter(|c| c.oper).cloned() {
            let mode = Self::user_msg(&conn, "MODE", vec![conn.nick.clone(), "+o".into()]);
            self.send(id, &mode);
        }
        log_event("irc_registered", &nick);
    }

    fn isupport_tokens(&self) -> Vec<String> {
        vec![
            format!("AWAYLEN={}", text::AWAYLEN),
            "CASEMAPPING=ascii".into(),
            "CHANLIMIT=#:50".into(),
            "CHANMODES=b,k,l,imnst".into(),
            format!("CHANNELLEN={}", text::CHANNELLEN),
            "CHANTYPES=#".into(),
            format!("CHATHISTORY={}", commands::HISTORY_LIMIT),
            format!("KICKLEN={}", text::KICKLEN),
            format!("MAXTARGETS={}", commands::MAX_TARGETS),
            format!("MODES={}", commands::MAX_MODES),
            "MSGREFTYPES=msgid,timestamp".into(),
            format!("NETWORK={}", self.config.network_name),
            format!("NICKLEN={}", text::NICKLEN),
            "PREFIX=(ov)@+".into(),
            format!(
                "TARGMAX=PRIVMSG:{0},NOTICE:{0},TAGMSG:{0},KICK:{0},NAMES:1,WHOIS:1",
                commands::MAX_TARGETS
            ),
            format!("TOPICLEN={}", text::TOPICLEN),
            format!("USERLEN={}", text::USERLEN),
            "UTF8ONLY".into(),
        ]
    }

    fn send_isupport(&mut self, id: ConnId) {
        let tokens = self.isupport_tokens();
        for chunk in tokens.chunks(12) {
            let mut params: Vec<&str> = chunk.iter().map(String::as_str).collect();
            params.push("are supported by this server");
            self.numeric(id, "005", &params);
        }
    }

    fn send_lusers(&mut self, id: ConnId) {
        let stats = self.stats();
        let visible = stats.users - stats.invisible;
        self.numeric(
            id,
            "251",
            &[&format!(
                "There are {visible} users and {} invisible on 1 servers",
                stats.invisible
            )],
        );
        if stats.opers > 0 {
            self.numeric(id, "252", &[&stats.opers.to_string(), "operator(s) online"]);
        }
        if stats.unregistered > 0 {
            self.numeric(
                id,
                "253",
                &[&stats.unregistered.to_string(), "unknown connection(s)"],
            );
        }
        self.numeric(id, "254", &[&stats.channels.to_string(), "channels formed"]);
        self.numeric(
            id,
            "255",
            &[&format!("I have {} clients and 0 servers", stats.users)],
        );
        let (users, max) = (stats.users.to_string(), stats.max_users.to_string());
        self.numeric(
            id,
            "265",
            &[
                &users,
                &max,
                &format!("Current local users {users}, max {max}"),
            ],
        );
        self.numeric(
            id,
            "266",
            &[
                &users,
                &max,
                &format!("Current global users {users}, max {max}"),
            ],
        );
    }

    fn send_motd(&mut self, id: ConnId) {
        let lines = self.config.motd.clone();
        if lines.is_empty() {
            self.numeric(id, "422", &["MOTD File is missing"]);
            return;
        }
        let server = self.config.server_name.clone();
        self.numeric(id, "375", &[&format!("- {server} Message of the day - ")]);
        for line in &lines {
            self.numeric(id, "372", &[&format!("- {line}")]);
        }
        self.numeric(id, "376", &["End of /MOTD command."]);
    }
}

/// A structured log line, for the platform's log search.
fn log_event(event: &str, detail: &str) {
    #[cfg(target_arch = "wasm32")]
    worker::console_log!("{}", serde_json::json!({"event": event, "detail": detail}));
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (event, detail);
}

#[cfg(test)]
mod tests;
