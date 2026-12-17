//! What the server remembers about connections and channels. Both kinds of
//! record are plain data that round-trips through JSON, because the server
//! sleeps between messages and rebuilds itself from them when it wakes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Identifies one client connection for as long as it lasts.
pub type ConnId = u64;

/// Capabilities the server offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    AwayNotify,
    Batch,
    CapNotify,
    Chathistory,
    EchoMessage,
    ExtendedJoin,
    InviteNotify,
    MessageTags,
    MultiPrefix,
    ServerTime,
    Setname,
    UserhostInNames,
    // New capabilities go last: each one's bit is saved with live connections.
    Sasl,
}

impl Cap {
    pub const ALL: [Cap; 13] = [
        Cap::AwayNotify,
        Cap::Batch,
        Cap::CapNotify,
        Cap::Chathistory,
        Cap::EchoMessage,
        Cap::ExtendedJoin,
        Cap::InviteNotify,
        Cap::MessageTags,
        Cap::MultiPrefix,
        Cap::ServerTime,
        Cap::Setname,
        Cap::UserhostInNames,
        Cap::Sasl,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cap::AwayNotify => "away-notify",
            Cap::Batch => "batch",
            Cap::CapNotify => "cap-notify",
            Cap::Chathistory => "draft/chathistory",
            Cap::EchoMessage => "echo-message",
            Cap::ExtendedJoin => "extended-join",
            Cap::InviteNotify => "invite-notify",
            Cap::MessageTags => "message-tags",
            Cap::MultiPrefix => "multi-prefix",
            Cap::ServerTime => "server-time",
            Cap::Setname => "setname",
            Cap::UserhostInNames => "userhost-in-names",
            Cap::Sasl => "sasl",
        }
    }

    pub fn from_name(name: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|cap| cap.name() == name)
    }

    pub fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// One client connection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conn {
    pub id: ConnId,
    /// Empty until the client sends NICK.
    pub nick: String,
    /// Empty until the client sends USER.
    pub user: String,
    pub realname: String,
    /// The cloaked host shown in hostmasks.
    pub host: String,
    /// Enabled capabilities, one bit per `Cap`.
    pub caps: u32,
    /// The client sent `CAP LS` or `CAP REQ` and has not sent `CAP END` yet.
    pub cap_negotiating: bool,
    /// The client asked for `CAP LS 302`, which implies cap-notify.
    pub cap_302: bool,
    pub registered: bool,
    pub password_ok: bool,
    pub away: Option<String>,
    pub oper: bool,
    pub invisible: bool,
    /// The client chose the binary WebSocket subprotocol.
    pub binary: bool,
    /// Milliseconds since 1970 when the connection opened.
    pub connected_at: i64,
    /// When the client last sent a message to a channel or user.
    pub idle_since: i64,
    /// When the client last sent anything.
    pub seen: i64,
    /// A keep-alive PING went out and has not been answered.
    pub pinged: bool,
    /// Flood control: lines the client may still send right now.
    pub tokens: f64,
    pub tokens_at: i64,
    /// Folded names of channels the client was invited to.
    pub invites: Vec<String>,
    /// The member account the client logged in to.
    pub account: Option<String>,
    /// A SASL PLAIN login in progress: the encoded credentials so far.
    pub sasl: Option<String>,
    /// Failed logins on this connection.
    pub login_failures: u8,
}

impl Conn {
    pub fn has(&self, cap: Cap) -> bool {
        self.caps & cap.bit() != 0
    }

    /// The nickname, or `*` before the client chose one, as numerics address it.
    pub fn name(&self) -> &str {
        if self.nick.is_empty() {
            "*"
        } else {
            &self.nick
        }
    }

    /// `nick!user@host`.
    pub fn mask(&self) -> String {
        format!("{}!{}@{}", self.name(), self.user, self.host)
    }
}

/// A member's status in a channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub op: bool,
    pub voice: bool,
}

impl Member {
    /// `@`, `+`, both or nothing; only the highest unless `all` is set.
    pub fn prefix(&self, all: bool) -> &'static str {
        match (self.op, self.voice) {
            (true, true) if all => "@+",
            (true, _) => "@",
            (false, true) => "+",
            (false, false) => "",
        }
    }
}

/// A ban on a channel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ban {
    pub mask: String,
    pub by: String,
    /// Seconds since 1970.
    pub at: i64,
}

/// One channel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    /// The name as it was first written.
    pub name: String,
    /// Seconds since 1970.
    pub created: i64,
    pub topic: String,
    pub topic_by: String,
    /// Seconds since 1970.
    pub topic_at: i64,
    pub invite_only: bool,
    pub moderated: bool,
    pub no_external: bool,
    pub secret: bool,
    pub topic_lock: bool,
    pub key: Option<String>,
    pub limit: Option<u32>,
    pub bans: Vec<Ban>,
    pub members: BTreeMap<ConnId, Member>,
    /// Milliseconds since 1970 of the last join, part or message.
    pub last_active: i64,
    /// Kept when empty and never handed to the first person who joins.
    pub permanent: bool,
}

impl Channel {
    pub fn new(name: &str, now_ms: i64) -> Self {
        Self {
            name: name.to_string(),
            created: now_ms / 1000,
            no_external: true,
            topic_lock: true,
            last_active: now_ms,
            ..Self::default()
        }
    }

    /// The channel's modes, like `+klnt`, and their parameters. The key is
    /// only shown to members.
    pub fn modes(&self, show_key: bool) -> (String, Vec<String>) {
        let mut letters = String::from("+");
        let mut params = Vec::new();
        if self.invite_only {
            letters.push('i');
        }
        if let Some(key) = &self.key {
            letters.push('k');
            params.push(if show_key { key.clone() } else { "*".into() });
        }
        if let Some(limit) = self.limit {
            letters.push('l');
            params.push(limit.to_string());
        }
        if self.moderated {
            letters.push('m');
        }
        if self.no_external {
            letters.push('n');
        }
        if self.secret {
            letters.push('s');
        }
        if self.topic_lock {
            letters.push('t');
        }
        (letters, params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_have_distinct_bits_and_names() {
        let mut bits = 0;
        for cap in Cap::ALL {
            assert_eq!(bits & cap.bit(), 0);
            bits |= cap.bit();
            assert_eq!(Cap::from_name(cap.name()), Some(cap));
        }
        assert_eq!(Cap::from_name("account-tag"), None);
        // Saved connections keep their bits: older capabilities never move.
        assert_eq!(Cap::UserhostInNames.bit(), 1 << 11);
        assert_eq!(Cap::Sasl.bit(), 1 << 12);
    }

    #[test]
    fn prefixes_follow_multi_prefix() {
        let both = Member {
            op: true,
            voice: true,
        };
        assert_eq!(both.prefix(true), "@+");
        assert_eq!(both.prefix(false), "@");
        assert_eq!(
            Member {
                op: false,
                voice: true
            }
            .prefix(false),
            "+"
        );
        assert_eq!(Member::default().prefix(true), "");
    }

    #[test]
    fn shows_modes_with_parameters() {
        let mut channel = Channel::new("#a", 0);
        assert_eq!(channel.modes(true), ("+nt".to_string(), vec![]));
        channel.key = Some("sekrit".into());
        channel.limit = Some(10);
        channel.secret = true;
        assert_eq!(
            channel.modes(true),
            (
                "+klnst".to_string(),
                vec!["sekrit".to_string(), "10".to_string()]
            )
        );
        assert_eq!(channel.modes(false).1, ["*", "10"]);
    }

    #[test]
    fn records_round_trip_through_json() {
        let mut channel = Channel::new("#Rust", 5_000);
        channel.members.insert(
            7,
            Member {
                op: true,
                voice: false,
            },
        );
        channel.bans.push(Ban {
            mask: "*!*@x".into(),
            by: "alice".into(),
            at: 5,
        });
        let json = serde_json::to_string(&channel).unwrap();
        assert_eq!(serde_json::from_str::<Channel>(&json).unwrap(), channel);

        let conn = Conn {
            id: 3,
            nick: "alice".into(),
            caps: Cap::ServerTime.bit(),
            ..Conn::default()
        };
        let json = serde_json::to_string(&conn).unwrap();
        assert_eq!(serde_json::from_str::<Conn>(&json).unwrap(), conn);
        // Records written by older versions still load.
        assert_eq!(serde_json::from_str::<Conn>("{\"id\":4}").unwrap().id, 4);
    }
}
