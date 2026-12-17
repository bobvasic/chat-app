//! The protocol side of one connection, without any I/O: registration,
//! capability negotiation, SASL, nickname fallback, ping replies and CTCP
//! answers. The connection task feeds it messages and sends what it returns.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::irc::{CaseMapping, Message, ctcp};

/// Capabilities the client understands, in the order they are requested.
const WANTED_CAPS: &[&str] = &[
    "multi-prefix",
    "server-time",
    "away-notify",
    "cap-notify",
    "chghost",
    "batch",
    "draft/chathistory",
    "sasl",
];
/// Messages of history asked for when joining a channel for the first time...
const HISTORY_ON_JOIN: &str = "50";
/// ...and at most this many to fill the gap after a reconnect.
const HISTORY_AFTER_RECONNECT: &str = "100";
/// At most one CTCP reply per interval, so nobody can make us flood ourselves off.
const CTCP_REPLY_INTERVAL: Duration = Duration::from_secs(2);
/// Alternative nicknames tried while registering before giving up.
const MAX_NICK_ATTEMPTS: u32 = 8;
/// Longest SASL payload chunk the protocol allows.
const SASL_CHUNK: usize = 400;

/// Credentials for SASL PLAIN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sasl {
    pub account: String,
    pub password: String,
}

/// A channel to join, with its key when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelJoin {
    pub name: String,
    pub key: Option<String>,
}

impl ChannelJoin {
    /// Reads `#channel` or `#channel key`.
    pub fn parse(entry: &str) -> Option<Self> {
        let mut parts = entry.split_whitespace();
        let name = parts.next()?.to_string();
        Some(Self {
            name,
            key: parts.next().map(str::to_string),
        })
    }
}

/// Who to log in as and what to join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    pub nick: String,
    pub username: String,
    pub realname: String,
    pub password: Option<String>,
    pub sasl: Option<Sasl>,
    pub channels: Vec<ChannelJoin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CapPhase {
    Listing,
    Requested,
    Authenticating,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaslPhase {
    Idle,
    Started,
    Sent,
    Finished,
}

/// What the session wants done after a message.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// Messages to send to the server.
    pub send: Vec<Message>,
    /// Our nickname, when this message completed registration.
    pub registered: Option<String>,
}

/// Registration and keep-alive state for one connection.
#[derive(Debug)]
pub struct Session {
    registration: Registration,
    nick: String,
    registered: bool,
    phase: CapPhase,
    available: BTreeMap<String, Option<String>>,
    enabled: BTreeSet<String>,
    sasl: SaslPhase,
    nick_attempts: u32,
    channels: Vec<ChannelJoin>,
    pending_keys: BTreeMap<String, String>,
    casemapping: CaseMapping,
    last_ctcp_reply: Option<Instant>,
    /// The server time of the newest message seen in each conversation, by
    /// folded name, so history after a reconnect starts where we left off.
    last_seen: BTreeMap<String, String>,
}

impl Session {
    pub fn new(registration: Registration) -> Self {
        Self {
            nick: registration.nick.clone(),
            channels: registration.channels.clone(),
            registration,
            registered: false,
            phase: CapPhase::Listing,
            available: BTreeMap::new(),
            enabled: BTreeSet::new(),
            sasl: SaslPhase::Idle,
            nick_attempts: 0,
            pending_keys: BTreeMap::new(),
            casemapping: CaseMapping::default(),
            last_ctcp_reply: None,
            last_seen: BTreeMap::new(),
        }
    }

    /// The nickname we have, or are trying to get.
    pub fn nick(&self) -> &str {
        &self.nick
    }

    pub fn is_registered(&self) -> bool {
        self.registered
    }

    /// Capabilities the server agreed to.
    pub fn enabled_caps(&self) -> impl Iterator<Item = &str> {
        self.enabled.iter().map(String::as_str)
    }

    /// Channels joined on this connection; they are rejoined after a reconnect.
    pub fn channels(&self) -> &[ChannelJoin] {
        &self.channels
    }

    /// The messages that open a new connection. Per-connection state is reset,
    /// but the channel list is kept so a reconnect rejoins it.
    pub fn start(&mut self) -> Vec<Message> {
        self.nick = self.registration.nick.clone();
        self.registered = false;
        self.phase = CapPhase::Listing;
        self.available.clear();
        self.enabled.clear();
        self.sasl = SaslPhase::Idle;
        self.nick_attempts = 0;
        self.casemapping = CaseMapping::default();

        let mut out = vec![Message::new("CAP", &["LS", "302"])];
        if let Some(password) = &self.registration.password {
            out.push(Message::new("PASS", &[password]));
        }
        out.push(Message::new("NICK", &[&self.nick]));
        out.push(Message::new(
            "USER",
            &[
                &self.registration.username,
                "0",
                "*",
                &self.registration.realname,
            ],
        ));
        out
    }

    /// Notes what the user sends, so channel keys survive a reconnect.
    pub fn on_send(&mut self, msg: &Message) {
        if msg.command != "JOIN" {
            return;
        }
        if let (Some(channels), Some(keys)) = (msg.param(0), msg.param(1)) {
            for (channel, key) in channels.split(',').zip(keys.split(',')) {
                if !key.is_empty() {
                    self.pending_keys
                        .insert(self.casemapping.fold(channel), key.to_string());
                }
            }
        }
    }

    /// Reacts to one message from the server.
    pub fn handle(&mut self, msg: &Message, now: Instant) -> Output {
        let mut out = Output::default();
        match msg.command.as_str() {
            "PING" => {
                let mut pong = Message::new("PONG", &[]);
                pong.params.clone_from(&msg.params);
                out.send.push(pong);
            }
            "CAP" => self.handle_cap(msg, &mut out),
            "AUTHENTICATE" => {
                if self.sasl == SaslPhase::Started && msg.param(0) == Some("+") {
                    self.send_credentials(&mut out);
                }
            }
            // Success, or failure: either way registration continues.
            "903" | "907" | "902" | "904" | "905" | "906" => self.finish_sasl(&mut out),
            "001" => {
                self.registered = true;
                self.phase = CapPhase::Done;
                if let Some(nick) = msg.param(0) {
                    self.nick = nick.to_string();
                }
                out.registered = Some(self.nick.clone());
                out.send.extend(join_messages(&self.channels));
            }
            "005" => {
                for token in msg.params.iter().skip(1) {
                    if let Some(value) = token.strip_prefix("CASEMAPPING=") {
                        self.casemapping = CaseMapping::from_token(value);
                    }
                }
            }
            "432" | "433" | "436" | "437" if !self.registered => {
                // 437 can also be about a channel, so only react when the
                // reply names the nickname we asked for.
                let about_us = msg
                    .param(1)
                    .is_none_or(|nick| self.casemapping.equals(nick, &self.nick));
                if about_us {
                    self.next_nick(&mut out);
                }
            }
            "NICK" => {
                if self.sent_by_me(msg)
                    && let Some(nick) = msg.param(0)
                {
                    self.nick = nick.to_string();
                }
            }
            "JOIN" => {
                if self.sent_by_me(msg)
                    && let Some(channel) = msg.param(0)
                {
                    self.remember_channel(channel);
                    self.request_history(channel, &mut out);
                }
            }
            "PART" => {
                if self.sent_by_me(msg)
                    && let Some(channel) = msg.param(0)
                {
                    self.forget_channel(channel);
                }
            }
            "KICK" => {
                let kicked = msg
                    .param(1)
                    .is_some_and(|nick| self.casemapping.equals(nick, &self.nick));
                if kicked && let Some(channel) = msg.param(0) {
                    self.forget_channel(channel);
                }
            }
            "PRIVMSG" | "NOTICE" => {
                if let (Some(target), Some(time)) = (msg.param(0), msg.tag("time")) {
                    self.last_seen
                        .insert(self.casemapping.fold(target), time.to_string());
                }
                // Requests inside a history batch were answered long ago.
                if msg.command == "PRIVMSG" && msg.tag("batch").is_none() {
                    self.answer_ctcp(msg, now, &mut out);
                }
            }
            _ => {}
        }
        out
    }

    /// Asks for what was said in `channel` while we were away: the latest
    /// messages on a first join, the gap since the last message we saw after
    /// a reconnect.
    fn request_history(&self, channel: &str, out: &mut Output) {
        if !self.enabled.contains("draft/chathistory") {
            return;
        }
        let since = self.last_seen.get(&self.casemapping.fold(channel));
        let (reference, limit) = match since {
            Some(time) => (format!("timestamp={time}"), HISTORY_AFTER_RECONNECT),
            None => ("*".to_string(), HISTORY_ON_JOIN),
        };
        out.send.push(Message::new(
            "CHATHISTORY",
            &["LATEST", channel, &reference, limit],
        ));
    }

    fn sent_by_me(&self, msg: &Message) -> bool {
        msg.source_nick()
            .is_some_and(|nick| self.casemapping.equals(nick, &self.nick))
    }

    fn handle_cap(&mut self, msg: &Message, out: &mut Output) {
        let Some(subcommand) = msg.param(1) else {
            return;
        };
        // "CAP * LS * :caps" means more lines follow; "CAP * LS :caps" is the last.
        let (more, list) = match (msg.param(2), msg.param(3)) {
            (Some("*"), Some(list)) => (true, list),
            (Some(list), _) => (false, list),
            (None, _) => (false, ""),
        };
        match subcommand.to_ascii_uppercase().as_str() {
            "LS" => {
                self.record_available(list);
                if !more && self.phase == CapPhase::Listing {
                    let wanted = self.wanted_caps(true);
                    if wanted.is_empty() {
                        self.end_negotiation(out);
                    } else {
                        self.phase = CapPhase::Requested;
                        out.send
                            .push(Message::new("CAP", &["REQ", &wanted.join(" ")]));
                    }
                }
            }
            "ACK" => {
                for cap in list.split_whitespace() {
                    match cap.strip_prefix('-') {
                        Some(removed) => {
                            self.enabled.remove(removed);
                        }
                        None => {
                            self.enabled.insert(cap.to_string());
                        }
                    }
                }
                if self.phase == CapPhase::Requested {
                    if self.enabled.contains("sasl")
                        && self.registration.sasl.is_some()
                        && self.sasl == SaslPhase::Idle
                    {
                        self.phase = CapPhase::Authenticating;
                        self.sasl = SaslPhase::Started;
                        out.send.push(Message::new("AUTHENTICATE", &["PLAIN"]));
                    } else {
                        self.end_negotiation(out);
                    }
                }
            }
            "NAK" => {
                if self.phase == CapPhase::Requested {
                    self.end_negotiation(out);
                }
            }
            "NEW" => {
                self.record_available(list);
                if self.phase == CapPhase::Done {
                    let wanted = self.wanted_caps(false);
                    if !wanted.is_empty() {
                        out.send
                            .push(Message::new("CAP", &["REQ", &wanted.join(" ")]));
                    }
                }
            }
            "DEL" => {
                for cap in list.split_whitespace() {
                    self.available.remove(cap);
                    self.enabled.remove(cap);
                }
            }
            _ => {}
        }
    }

    fn record_available(&mut self, list: &str) {
        for token in list.split_whitespace() {
            let (name, value) = match token.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (token, None),
            };
            self.available.insert(name.to_string(), value);
        }
    }

    fn wanted_caps(&self, allow_sasl: bool) -> Vec<&'static str> {
        WANTED_CAPS
            .iter()
            .copied()
            .filter(|cap| self.available.contains_key(*cap) && !self.enabled.contains(*cap))
            .filter(|cap| *cap != "sasl" || (allow_sasl && self.sasl_usable()))
            .collect()
    }

    fn sasl_usable(&self) -> bool {
        self.registration.sasl.is_some()
            && match self.available.get("sasl") {
                Some(Some(mechanisms)) => mechanisms
                    .split(',')
                    .any(|mechanism| mechanism.eq_ignore_ascii_case("PLAIN")),
                _ => true,
            }
    }

    fn end_negotiation(&mut self, out: &mut Output) {
        if self.phase != CapPhase::Done {
            self.phase = CapPhase::Done;
            out.send.push(Message::new("CAP", &["END"]));
        }
    }

    fn send_credentials(&mut self, out: &mut Output) {
        let Some(sasl) = &self.registration.sasl else {
            return;
        };
        let payload = base64_encode(
            format!("{}\0{}\0{}", sasl.account, sasl.account, sasl.password).as_bytes(),
        );
        let mut rest = payload.as_str();
        loop {
            let (chunk, tail) = rest.split_at(rest.len().min(SASL_CHUNK));
            out.send.push(Message::new("AUTHENTICATE", &[chunk]));
            rest = tail;
            if rest.is_empty() {
                // A payload that fills the last chunk exactly ends with "+".
                if chunk.len() == SASL_CHUNK {
                    out.send.push(Message::new("AUTHENTICATE", &["+"]));
                }
                break;
            }
        }
        self.sasl = SaslPhase::Sent;
    }

    fn finish_sasl(&mut self, out: &mut Output) {
        if self.sasl != SaslPhase::Idle {
            self.sasl = SaslPhase::Finished;
        }
        if !self.registered && self.phase == CapPhase::Authenticating {
            self.end_negotiation(out);
        }
    }

    fn next_nick(&mut self, out: &mut Output) {
        self.nick_attempts += 1;
        if self.nick_attempts > MAX_NICK_ATTEMPTS {
            return;
        }
        self.nick = alternative_nick(&self.registration.nick, self.nick_attempts);
        out.send.push(Message::new("NICK", &[&self.nick]));
    }

    fn remember_channel(&mut self, channel: &str) {
        let casemapping = self.casemapping;
        let folded = casemapping.fold(channel);
        let key = self.pending_keys.remove(&folded);
        match self
            .channels
            .iter_mut()
            .find(|known| casemapping.fold(&known.name) == folded)
        {
            Some(known) => {
                known.name = channel.to_string();
                if key.is_some() {
                    known.key = key;
                }
            }
            None => self.channels.push(ChannelJoin {
                name: channel.to_string(),
                key,
            }),
        }
    }

    fn forget_channel(&mut self, channel: &str) {
        let casemapping = self.casemapping;
        let folded = casemapping.fold(channel);
        self.channels
            .retain(|known| casemapping.fold(&known.name) != folded);
    }

    fn answer_ctcp(&mut self, msg: &Message, now: Instant, out: &mut Output) {
        let (Some(nick), Some(text)) = (msg.source_nick(), msg.param(1)) else {
            return;
        };
        let Some((command, args)) = ctcp::parse(text) else {
            return;
        };
        let reply = match command.as_str() {
            "VERSION" => format!("{} {}", crate::APP_NAME, crate::VERSION),
            "PING" => args,
            "TIME" => chrono::Local::now().to_rfc2822(),
            "CLIENTINFO" => "ACTION CLIENTINFO PING TIME VERSION".to_string(),
            _ => return,
        };
        if self
            .last_ctcp_reply
            .is_some_and(|last| now.duration_since(last) < CTCP_REPLY_INTERVAL)
        {
            return;
        }
        self.last_ctcp_reply = Some(now);
        out.send
            .push(Message::notice(nick, &ctcp::encode(&command, &reply)));
    }
}

/// The nickname to try after `attempt` refusals: `nick_`, `nick__`,
/// `nick___`, then a short stem with three digits.
pub fn alternative_nick(base: &str, attempt: u32) -> String {
    match attempt {
        0 => base.to_string(),
        1..=3 => format!("{base}{}", "_".repeat(attempt as usize)),
        _ => {
            let stem: String = base.chars().take(6).collect();
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.subsec_nanos());
            let number = nanos.wrapping_mul(2_654_435_761).wrapping_add(attempt) % 1000;
            format!("{stem}{number:03}")
        }
    }
}

/// JOIN commands for `channels`, several channels per line. Channels with
/// keys come first so the key list lines up with the channel list.
pub fn join_messages(channels: &[ChannelJoin]) -> Vec<Message> {
    const MAX_LEN: usize = 400;
    let (keyed, open): (Vec<&ChannelJoin>, Vec<&ChannelJoin>) =
        channels.iter().partition(|channel| channel.key.is_some());
    let mut messages = Vec::new();
    let mut names = String::new();
    let mut keys = String::new();
    for channel in keyed.into_iter().chain(open) {
        let key_len = channel.key.as_ref().map_or(0, String::len);
        if !names.is_empty()
            && names.len() + keys.len() + channel.name.len() + key_len + 2 > MAX_LEN
        {
            messages.push(join_message(&names, &keys));
            names.clear();
            keys.clear();
        }
        if !names.is_empty() {
            names.push(',');
        }
        names.push_str(&channel.name);
        if let Some(key) = &channel.key {
            if !keys.is_empty() {
                keys.push(',');
            }
            keys.push_str(key);
        }
    }
    if !names.is_empty() {
        messages.push(join_message(&names, &keys));
    }
    messages
}

fn join_message(names: &str, keys: &str) -> Message {
    if keys.is_empty() {
        Message::new("JOIN", &[names])
    } else {
        Message::new("JOIN", &[names, keys])
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let bytes = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(bytes[0]) << 16) | (u32::from(bytes[1]) << 8) | u32::from(bytes[2]);
        out.push(char::from(TABLE[(n >> 18) as usize & 63]));
        out.push(char::from(TABLE[(n >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[(n >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[n as usize & 63])
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registration() -> Registration {
        Registration {
            nick: "alice".into(),
            username: "alice".into(),
            realname: "Alice Example".into(),
            password: None,
            sasl: None,
            channels: vec![ChannelJoin::parse("#rust").unwrap()],
        }
    }

    fn handle(session: &mut Session, line: &str) -> Output {
        session.handle(&Message::parse(line).unwrap(), Instant::now())
    }

    fn wire(output: &Output) -> Vec<String> {
        output.send.iter().map(Message::to_wire).collect()
    }

    #[test]
    fn starts_with_cap_nick_and_user() {
        let mut session = Session::new(registration());
        let start: Vec<String> = session.start().iter().map(Message::to_wire).collect();
        assert_eq!(
            start,
            ["CAP LS 302", "NICK alice", "USER alice 0 * :Alice Example"]
        );
    }

    #[test]
    fn sends_server_password_before_nick() {
        let mut reg = registration();
        reg.password = Some("hunter2".into());
        let mut session = Session::new(reg);
        let start: Vec<String> = session.start().iter().map(Message::to_wire).collect();
        assert_eq!(start[1], "PASS hunter2");
        assert_eq!(start[2], "NICK alice");
    }

    #[test]
    fn requests_supported_caps_and_ends_negotiation() {
        let mut session = Session::new(registration());
        session.start();
        let out = handle(
            &mut session,
            ":srv CAP * LS :multi-prefix sasl=PLAIN,EXTERNAL server-time unknown-cap",
        );
        // No SASL credentials configured, so sasl is not requested.
        assert_eq!(wire(&out), ["CAP REQ :multi-prefix server-time"]);
        let out = handle(&mut session, ":srv CAP alice ACK :multi-prefix server-time");
        assert_eq!(wire(&out), ["CAP END"]);
        let caps: Vec<&str> = session.enabled_caps().collect();
        assert_eq!(caps, ["multi-prefix", "server-time"]);
    }

    #[test]
    fn waits_for_the_last_line_of_a_multiline_ls() {
        let mut session = Session::new(registration());
        session.start();
        assert!(
            handle(&mut session, ":srv CAP * LS * :multi-prefix")
                .send
                .is_empty()
        );
        let out = handle(&mut session, ":srv CAP * LS :away-notify");
        assert_eq!(wire(&out), ["CAP REQ :multi-prefix away-notify"]);
    }

    #[test]
    fn ends_negotiation_when_nothing_is_wanted_or_refused() {
        let mut session = Session::new(registration());
        session.start();
        assert_eq!(
            wire(&handle(&mut session, ":srv CAP * LS :foo bar")),
            ["CAP END"]
        );

        let mut session = Session::new(registration());
        session.start();
        handle(&mut session, ":srv CAP * LS :multi-prefix");
        assert_eq!(
            wire(&handle(&mut session, ":srv CAP * NAK :multi-prefix")),
            ["CAP END"]
        );
    }

    #[test]
    fn authenticates_with_sasl_plain() {
        let mut reg = registration();
        reg.sasl = Some(Sasl {
            account: "alice".into(),
            password: "secret".into(),
        });
        let mut session = Session::new(reg);
        session.start();
        let out = handle(&mut session, ":srv CAP * LS :sasl=PLAIN server-time");
        assert_eq!(wire(&out), ["CAP REQ :server-time sasl"]);
        let out = handle(&mut session, ":srv CAP alice ACK :server-time sasl");
        assert_eq!(wire(&out), ["AUTHENTICATE PLAIN"]);
        let out = handle(&mut session, "AUTHENTICATE +");
        assert_eq!(
            wire(&out),
            [format!(
                "AUTHENTICATE {}",
                base64_encode(b"alice\0alice\0secret")
            )]
        );
        let out = handle(
            &mut session,
            ":srv 903 alice :SASL authentication successful",
        );
        assert_eq!(wire(&out), ["CAP END"]);
    }

    #[test]
    fn continues_registration_when_sasl_fails() {
        let mut reg = registration();
        reg.sasl = Some(Sasl {
            account: "alice".into(),
            password: "wrong".into(),
        });
        let mut session = Session::new(reg);
        session.start();
        handle(&mut session, ":srv CAP * LS :sasl");
        handle(&mut session, ":srv CAP alice ACK :sasl");
        handle(&mut session, "AUTHENTICATE +");
        let out = handle(&mut session, ":srv 904 alice :SASL authentication failed");
        assert_eq!(wire(&out), ["CAP END"]);
    }

    #[test]
    fn skips_sasl_when_plain_is_not_offered() {
        let mut reg = registration();
        reg.sasl = Some(Sasl {
            account: "a".into(),
            password: "b".into(),
        });
        let mut session = Session::new(reg);
        session.start();
        let out = handle(&mut session, ":srv CAP * LS :sasl=EXTERNAL");
        assert_eq!(wire(&out), ["CAP END"]);
    }

    #[test]
    fn splits_long_sasl_payloads() {
        let mut reg = registration();
        // 3 + 1 + 3 + 1 + 292 bytes = 300 bytes, which encode to exactly 400.
        reg.sasl = Some(Sasl {
            account: "abc".into(),
            password: "p".repeat(292),
        });
        let mut session = Session::new(reg);
        session.start();
        handle(&mut session, ":srv CAP * LS :sasl");
        handle(&mut session, ":srv CAP alice ACK :sasl");
        let out = handle(&mut session, "AUTHENTICATE +");
        assert_eq!(out.send.len(), 2);
        assert_eq!(out.send[0].params[0].len(), 400);
        assert_eq!(out.send[1].to_wire(), "AUTHENTICATE +");
    }

    #[test]
    fn falls_back_to_other_nicknames_while_registering() {
        let mut session = Session::new(registration());
        session.start();
        let out = handle(&mut session, ":srv 433 * alice :Nickname is already in use");
        assert_eq!(wire(&out), ["NICK alice_"]);
        let out = handle(
            &mut session,
            ":srv 433 * alice_ :Nickname is already in use",
        );
        assert_eq!(wire(&out), ["NICK alice__"]);
        // A 437 about some other name is not about us.
        assert!(
            handle(&mut session, ":srv 437 * #chan :Channel is unavailable")
                .send
                .is_empty()
        );

        let out = handle(&mut session, ":srv 001 alice__ :Welcome");
        assert_eq!(out.registered.as_deref(), Some("alice__"));
        assert_eq!(session.nick(), "alice__");
        assert!(
            handle(
                &mut session,
                ":srv 433 alice__ bob :Nickname is already in use"
            )
            .send
            .is_empty()
        );
    }

    #[test]
    fn joins_channels_after_registration() {
        let mut session = Session::new(registration());
        session.start();
        let out = handle(&mut session, ":srv 001 alice :Welcome");
        assert_eq!(wire(&out), ["JOIN #rust"]);
        assert!(session.is_registered());
    }

    #[test]
    fn answers_ping_with_the_same_token() {
        let mut session = Session::new(registration());
        assert_eq!(
            wire(&handle(&mut session, "PING :irc.example.net")),
            ["PONG irc.example.net"]
        );
        assert_eq!(
            wire(&handle(&mut session, "PING :two words")),
            ["PONG :two words"]
        );
    }

    #[test]
    fn rejoins_current_channels_after_reconnect() {
        let mut session = Session::new(registration());
        session.start();
        handle(&mut session, ":srv 001 alice :Welcome");
        session.on_send(&Message::new("JOIN", &["#secret", "key"]));
        handle(&mut session, ":alice!a@h JOIN #secret");
        handle(&mut session, ":alice!a@h JOIN #extra");
        handle(&mut session, ":alice!a@h PART #rust :bye");
        handle(&mut session, ":op!o@h KICK #extra alice :out");
        handle(&mut session, ":alice!a@h NICK :alice2");
        assert_eq!(session.nick(), "alice2");

        session.start();
        assert_eq!(session.nick(), "alice");
        let out = handle(&mut session, ":srv 001 alice :Welcome back");
        assert_eq!(wire(&out), ["JOIN #secret key"]);
    }

    #[test]
    fn answers_ctcp_requests_with_a_rate_limit() {
        let mut session = Session::new(registration());
        let now = Instant::now();
        let request = Message::parse(":bob!b@h PRIVMSG alice :\u{1}VERSION\u{1}").unwrap();
        let out = session.handle(&request, now);
        assert_eq!(
            wire(&out),
            [format!(
                "NOTICE bob :\u{1}VERSION {} {}\u{1}",
                crate::APP_NAME,
                crate::VERSION
            )]
        );
        assert!(
            session
                .handle(&request, now + Duration::from_millis(500))
                .send
                .is_empty()
        );
        let ping = Message::parse(":bob!b@h PRIVMSG alice :\u{1}PING 42\u{1}").unwrap();
        let out = session.handle(&ping, now + Duration::from_secs(3));
        assert_eq!(wire(&out), ["NOTICE bob :\u{1}PING 42\u{1}"]);
        // Actions are messages, not requests.
        let action = Message::parse(":bob!b@h PRIVMSG alice :\u{1}ACTION waves\u{1}").unwrap();
        assert!(
            session
                .handle(&action, now + Duration::from_secs(9))
                .send
                .is_empty()
        );
    }

    #[test]
    fn requests_new_caps_after_registration() {
        let mut session = Session::new(registration());
        session.start();
        handle(&mut session, ":srv CAP * LS :cap-notify");
        handle(&mut session, ":srv CAP alice ACK :cap-notify");
        handle(&mut session, ":srv 001 alice :Welcome");
        let out = handle(&mut session, ":srv CAP alice NEW :away-notify sasl");
        assert_eq!(wire(&out), ["CAP REQ away-notify"]);
        handle(&mut session, ":srv CAP alice ACK :away-notify");
        handle(&mut session, ":srv CAP alice DEL :away-notify");
        assert!(!session.enabled_caps().any(|cap| cap == "away-notify"));
    }

    #[test]
    fn asks_for_history_on_join_and_after_a_reconnect() {
        let mut session = Session::new(registration());
        session.start();
        handle(
            &mut session,
            ":srv CAP * LS :batch draft/chathistory server-time",
        );
        handle(
            &mut session,
            ":srv CAP alice ACK :batch draft/chathistory server-time",
        );
        handle(&mut session, ":srv 001 alice :Welcome");
        let out = handle(&mut session, ":alice!a@h JOIN #rust");
        assert_eq!(wire(&out), ["CHATHISTORY LATEST #rust * 50"]);
        handle(
            &mut session,
            "@time=2026-12-17T08:00:00.000Z :bob!b@h PRIVMSG #Rust :hi",
        );
        // The connection drops; the same session reconnects.
        session.start();
        handle(
            &mut session,
            ":srv CAP * LS :batch draft/chathistory server-time",
        );
        handle(
            &mut session,
            ":srv CAP alice ACK :batch draft/chathistory server-time",
        );
        handle(&mut session, ":srv 001 alice :Welcome");
        let out = handle(&mut session, ":alice!a@h JOIN #rust");
        assert_eq!(
            wire(&out),
            ["CHATHISTORY LATEST #rust timestamp=2026-12-17T08:00:00.000Z 100"]
        );
        // Others joining don't trigger anything.
        assert!(wire(&handle(&mut session, ":bob!b@h JOIN #rust")).is_empty());
    }

    #[test]
    fn needs_the_capability_for_history() {
        let mut session = Session::new(registration());
        session.start();
        handle(&mut session, ":srv CAP * LS :server-time");
        handle(&mut session, ":srv 001 alice :Welcome");
        assert!(wire(&handle(&mut session, ":alice!a@h JOIN #rust")).is_empty());
    }

    #[test]
    fn ignores_ctcp_requests_from_history() {
        let mut session = Session::new(registration());
        session.start();
        let old = handle(
            &mut session,
            "@batch=h1;time=2026-12-17T08:00:00.000Z :bob!b@h PRIVMSG alice :\u{1}VERSION\u{1}",
        );
        assert!(old.send.is_empty());
        let live = handle(&mut session, ":bob!b@h PRIVMSG alice :\u{1}VERSION\u{1}");
        assert_eq!(live.send.len(), 1);
    }

    #[test]
    fn picks_alternative_nicknames() {
        assert_eq!(alternative_nick("alice", 0), "alice");
        assert_eq!(alternative_nick("alice", 1), "alice_");
        assert_eq!(alternative_nick("alice", 3), "alice___");
        let fallback = alternative_nick("verylongnick", 4);
        assert!(fallback.starts_with("verylo"));
        assert_eq!(fallback.len(), 9);
    }

    #[test]
    fn packs_channels_into_join_lines() {
        let channels = vec![
            ChannelJoin::parse("#a").unwrap(),
            ChannelJoin::parse("#b secret").unwrap(),
            ChannelJoin::parse("#c").unwrap(),
        ];
        let lines: Vec<String> = join_messages(&channels)
            .iter()
            .map(Message::to_wire)
            .collect();
        assert_eq!(lines, ["JOIN #b,#a,#c secret"]);

        let many: Vec<ChannelJoin> = (0..60)
            .map(|i| ChannelJoin::parse(&format!("#channel-number-{i}")).unwrap())
            .collect();
        let lines = join_messages(&many);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| line.to_wire().len() < 450));
        let total: usize = lines
            .iter()
            .map(|line| line.params[0].split(',').count())
            .sum();
        assert_eq!(total, 60);
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"\0user\0pass"), "AHVzZXIAcGFzcw==");
    }
}
