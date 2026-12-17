//! Command handlers.

use irc_proto::{Message, Source, Tag};

use super::accounts::{self, Account};
use super::history::{self, Ref, Selector};
use super::state::{Ban, Cap, Channel, ConnId, Member};
use super::text::{
    self, fold, iso_time, mask_matches, normalize_mask, sanitize_user, truncate, valid_channel,
    valid_key, valid_nick,
};
use super::{Entry, Network, Outbound};

/// Most messages one CHATHISTORY command returns.
pub const HISTORY_LIMIT: usize = 100;
/// Most targets in one PRIVMSG, NOTICE, TAGMSG or KICK.
pub const MAX_TARGETS: usize = 4;
/// Most mode changes with a parameter in one MODE command.
pub const MAX_MODES: usize = 6;
/// Most channels one client can be in.
const MAX_CHANNELS: usize = 50;
/// Most bans on one channel.
const MAX_BANS: usize = 100;
/// Most pending invitations one client keeps.
const MAX_INVITES: usize = 20;
/// SASL sends credentials in chunks of this many bytes; a full chunk means
/// more follow.
const SASL_CHUNK: usize = 400;
/// Longest SASL PLAIN message accepted, encoded.
const MAX_SASL_BYTES: usize = 1200;

impl Network {
    // ---- Registration ---------------------------------------------------

    pub(super) fn cmd_cap(&mut self, id: ConnId, msg: &Message) {
        let sub = msg.param(0).unwrap_or("").to_ascii_uppercase();
        let offered: Vec<Cap> = Cap::ALL
            .into_iter()
            .filter(|cap| self.offers(*cap))
            .collect();
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        match sub.as_str() {
            "LS" => {
                if !conn.registered {
                    conn.cap_negotiating = true;
                }
                if msg
                    .param(1)
                    .and_then(|v| v.parse::<u32>().ok())
                    .is_some_and(|v| v >= 302)
                {
                    conn.cap_302 = true;
                    conn.caps |= Cap::CapNotify.bit();
                }
                self.dirty_conns.insert(id);
                let cap_302 = conn.cap_302;
                let list: Vec<&str> = offered
                    .iter()
                    .map(|cap| match cap {
                        // Clients that speak CAP 302 learn the mechanisms up front.
                        Cap::Sasl if cap_302 => "sasl=PLAIN",
                        _ => cap.name(),
                    })
                    .collect();
                self.cap_reply(id, "LS", &list.join(" "));
            }
            "LIST" => {
                let enabled: Vec<&str> = Cap::ALL
                    .iter()
                    .filter(|cap| conn.has(**cap))
                    .map(|cap| cap.name())
                    .collect();
                self.cap_reply(id, "LIST", &enabled.join(" "));
            }
            "REQ" => {
                if !conn.registered {
                    conn.cap_negotiating = true;
                }
                let requested = msg.param(1).unwrap_or("").trim().to_string();
                let (mut add, mut remove, mut known) = (0u32, 0u32, true);
                for token in requested.split_whitespace() {
                    let (negate, name) = match token.strip_prefix('-') {
                        Some(name) => (true, name),
                        None => (false, token),
                    };
                    match Cap::from_name(name).filter(|cap| offered.contains(cap)) {
                        // Clients that spoke CAP 302 keep cap-notify.
                        Some(Cap::CapNotify) if negate && conn.cap_302 => known = false,
                        Some(cap) if negate => remove |= cap.bit(),
                        Some(cap) => add |= cap.bit(),
                        None => known = false,
                    }
                }
                if known && !requested.is_empty() {
                    conn.caps = (conn.caps | add) & !remove;
                    self.dirty_conns.insert(id);
                    self.cap_reply(id, "ACK", &requested);
                } else {
                    self.cap_reply(id, "NAK", &requested);
                }
            }
            "END" => {
                conn.cap_negotiating = false;
                self.dirty_conns.insert(id);
                self.try_register(id);
            }
            _ => {
                let sub = if sub.is_empty() { "*".to_string() } else { sub };
                self.numeric(id, "410", &[&sub, "Invalid CAP command"]);
            }
        }
    }

    fn cap_reply(&mut self, id: ConnId, sub: &str, list: &str) {
        let Some(conn) = self.conns.get(&id) else {
            return;
        };
        let msg = self.server_msg(
            "CAP",
            vec![conn.name().to_string(), sub.to_string(), list.to_string()],
        );
        self.send(id, &msg);
    }

    pub(super) fn cmd_pass(&mut self, id: ConnId, msg: &Message) {
        if self.conns.get(&id).is_some_and(|c| c.registered) {
            self.numeric(id, "462", &["You may not reregister"]);
            return;
        }
        let Some(given) = msg.param(0) else {
            self.numeric(id, "461", &["PASS", "Not enough parameters"]);
            return;
        };
        if self.config.members_only {
            // Clients without SASL log in with `PASS account:key`.
            let account = given
                .split_once(':')
                .and_then(|(name, key)| self.accounts.verify(name, key));
            match account {
                Some(account) => self.log_in(id, account),
                None => {
                    self.numeric(id, "464", &["Password incorrect"]);
                    self.remove_conn(id, "Bad password", true);
                }
            }
            return;
        }
        let ok = match &self.config.password {
            Some(expected) => crate::auth::password_matches(given, expected),
            None => true,
        };
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.password_ok = ok;
        }
        self.dirty_conns.insert(id);
    }

    pub(super) fn cmd_nick(&mut self, id: ConnId, msg: &Message) {
        let Some(new) = msg.param(0).filter(|n| !n.is_empty()) else {
            self.numeric(id, "431", &["No nickname given"]);
            return;
        };
        if !valid_nick(new) {
            self.numeric(id, "432", &[new, "Erroneous nickname"]);
            return;
        }
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        if self.config.members_only {
            if !conn.registered {
                // The nickname is settled at registration, once the client
                // has logged in; until then it holds no name.
                if let Some(conn) = self.conns.get_mut(&id) {
                    conn.nick = new.to_string();
                }
                self.dirty_conns.insert(id);
                self.try_register(id);
                return;
            }
            let account = conn.account.as_deref().unwrap_or_default();
            if !accounts::owns_nick(account, new) {
                self.numeric(
                    id,
                    "432",
                    &[
                        new,
                        "Erroneous nickname: here nicknames start with your account name",
                    ],
                );
                return;
            }
        }
        let key = fold(new);
        if self.nicks.get(&key).is_some_and(|other| *other != id) {
            self.numeric(id, "433", &[new, "Nickname is already in use"]);
            return;
        }
        if conn.nick == new {
            return;
        }
        if conn.registered {
            let mut out = Outbound::new(
                Self::user_msg(&conn, "NICK", vec![new.to_string()]),
                self.now,
            );
            self.deliver(id, &mut out);
            for peer in self.peers(id) {
                self.deliver(peer, &mut out);
            }
        }
        self.nicks.remove(&fold(&conn.nick));
        self.nicks.insert(key, id);
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.nick = new.to_string();
        }
        self.dirty_conns.insert(id);
        self.try_register(id);
    }

    pub(super) fn cmd_user(&mut self, id: ConnId, msg: &Message) {
        if self.conns.get(&id).is_some_and(|c| c.registered) {
            self.numeric(id, "462", &["You may not reregister"]);
            return;
        }
        let (Some(user), Some(realname)) = (msg.param(0), msg.param(3)) else {
            self.numeric(id, "461", &["USER", "Not enough parameters"]);
            return;
        };
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.user = sanitize_user(user);
            conn.realname = truncate(realname, text::REALNAMELEN).to_string();
        }
        self.dirty_conns.insert(id);
        self.try_register(id);
    }

    /// SASL PLAIN: `AUTHENTICATE PLAIN`, then the base64 of
    /// `authzid NUL account NUL key` in chunks of 400 bytes.
    pub(super) fn cmd_authenticate(&mut self, id: ConnId, msg: &Message) {
        let Some(conn) = self.conns.get(&id) else {
            return;
        };
        if !self.config.members_only || !conn.has(Cap::Sasl) {
            self.numeric(id, "904", &["SASL authentication failed"]);
            return;
        }
        if conn.registered || conn.account.is_some() {
            self.numeric(id, "907", &["You have already authenticated using SASL"]);
            return;
        }
        let Some(arg) = msg.param(0).filter(|a| !a.is_empty()).map(str::to_string) else {
            self.numeric(id, "461", &["AUTHENTICATE", "Not enough parameters"]);
            return;
        };
        let pending = conn.sasl.clone();
        if arg == "*" {
            self.set_sasl(id, None);
            self.numeric(id, "906", &["SASL authentication aborted"]);
            return;
        }
        let Some(mut encoded) = pending else {
            if arg.eq_ignore_ascii_case("PLAIN") {
                self.set_sasl(id, Some(String::new()));
                let go_ahead = Message::new("AUTHENTICATE", &["+"]);
                self.send(id, &go_ahead);
            } else {
                self.numeric(id, "908", &["PLAIN", "are available SASL mechanisms"]);
                self.numeric(id, "904", &["SASL authentication failed"]);
            }
            return;
        };
        if arg != "+" {
            encoded.push_str(&arg);
        }
        if encoded.len() > MAX_SASL_BYTES {
            self.set_sasl(id, None);
            self.numeric(id, "905", &["SASL message too long"]);
            self.login_failed(id, "");
            return;
        }
        if arg.len() == SASL_CHUNK {
            self.set_sasl(id, Some(encoded));
            return;
        }
        self.set_sasl(id, None);
        let credentials = crate::auth::base64_decode(&encoded)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default();
        let mut parts = credentials.split('\0');
        let (authzid, name, key) = (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        // Logging in as someone else isn't a thing here.
        let same = authzid.is_empty() || fold(authzid) == fold(name);
        let account = if same && parts.next().is_none() {
            self.accounts.verify(name, key)
        } else {
            None
        };
        match account {
            Some(account) => {
                self.log_in(id, account);
                self.numeric(id, "903", &["SASL authentication successful"]);
            }
            None => {
                self.numeric(id, "904", &["SASL authentication failed"]);
                let name = truncate(name, accounts::ACCOUNTLEN).to_string();
                self.login_failed(id, &name);
            }
        }
    }

    fn set_sasl(&mut self, id: ConnId, state: Option<String>) {
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.sasl = state;
            self.dirty_conns.insert(id);
        }
    }

    /// The client proved it holds the account's key. Its host becomes the
    /// account's, so no one ever sees a member's address.
    fn log_in(&mut self, id: ConnId, account: Account) {
        let host = format!("{}/{}", self.config.member_host, account.name);
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.account = Some(account.name.clone());
        conn.host = host;
        conn.oper = account.oper;
        conn.login_failures = 0;
        let mask = conn.mask();
        self.dirty_conns.insert(id);
        self.accounts.logged_in(&account.name, self.now);
        self.numeric(
            id,
            "900",
            &[
                &mask,
                &account.name,
                &format!("You are now logged in as {}", account.name),
            ],
        );
        super::log_event("irc_login", &account.name);
    }

    /// Counts a failed login; too many close the connection.
    fn login_failed(&mut self, id: ConnId, name: &str) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.login_failures = conn.login_failures.saturating_add(1);
        let failures = conn.login_failures;
        self.dirty_conns.insert(id);
        super::log_event("irc_login_failed", name);
        if failures >= super::MAX_LOGIN_FAILURES {
            self.remove_conn(id, "Too many failed logins", true);
        }
    }

    pub(super) fn cmd_ping(&mut self, id: ConnId, msg: &Message) {
        let Some(token) = msg.param(0) else {
            self.numeric(id, "409", &["No origin specified"]);
            return;
        };
        let server = self.config.server_name.clone();
        let pong = self.server_msg("PONG", vec![server, token.to_string()]);
        self.send(id, &pong);
    }

    // ---- Channels -------------------------------------------------------

    pub(super) fn cmd_join(&mut self, id: ConnId, msg: &Message) {
        let Some(list) = msg.param(0) else {
            self.numeric(id, "461", &["JOIN", "Not enough parameters"]);
            return;
        };
        if list == "0" {
            let joined: Vec<String> = self
                .channels
                .iter()
                .filter(|(_, c)| c.members.contains_key(&id))
                .map(|(key, _)| key.clone())
                .collect();
            for key in joined {
                self.part(id, &key, Some("Left all channels"));
            }
            return;
        }
        let keys: Vec<&str> = msg
            .param(1)
            .map(|k| k.split(',').collect())
            .unwrap_or_default();
        for (index, name) in list.split(',').enumerate() {
            if name.is_empty() {
                continue;
            }
            if !valid_channel(name) {
                self.numeric(id, "403", &[name, "No such channel"]);
                continue;
            }
            self.join(id, name, keys.get(index).copied());
        }
    }

    fn join(&mut self, id: ConnId, name: &str, key: Option<&str>) {
        let folded = fold(name);
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        if self
            .channels
            .get(&folded)
            .is_some_and(|c| c.members.contains_key(&id))
        {
            return;
        }
        let joined = self
            .channels
            .values()
            .filter(|c| c.members.contains_key(&id))
            .count();
        if joined >= MAX_CHANNELS {
            self.numeric(id, "405", &[name, "You have joined too many channels"]);
            return;
        }
        let invited = conn.invites.contains(&folded);
        if let Some(channel) = self.channels.get(&folded)
            && !invited
            && !conn.oper
        {
            let refusal = if channel.invite_only {
                Some(("473", "Cannot join channel (+i)"))
            } else if channel.key.as_deref().is_some_and(|k| key != Some(k)) {
                Some(("475", "Cannot join channel (+k)"))
            } else if channel
                .limit
                .is_some_and(|limit| channel.members.len() >= limit as usize)
            {
                Some(("471", "Cannot join channel (+l)"))
            } else if channel
                .bans
                .iter()
                .any(|ban| mask_matches(&ban.mask, &conn.mask()))
            {
                Some(("474", "Cannot join channel (+b)"))
            } else {
                None
            };
            if let Some((code, text)) = refusal {
                let shown = channel.name.clone();
                self.numeric(id, code, &[&shown, text]);
                return;
            }
        }
        let now = self.now;
        let channel = self
            .channels
            .entry(folded.clone())
            .or_insert_with(|| Channel::new(name, now));
        let first = channel.members.is_empty() && !channel.permanent;
        channel.members.insert(
            id,
            Member {
                op: first,
                voice: false,
            },
        );
        channel.last_active = now;
        let shown = channel.name.clone();
        let (topic, topic_by, topic_at) = (
            channel.topic.clone(),
            channel.topic_by.clone(),
            channel.topic_at,
        );
        self.dirty_channels.insert(folded.clone());
        if invited && let Some(conn) = self.conns.get_mut(&id) {
            conn.invites.retain(|c| *c != folded);
            self.dirty_conns.insert(id);
        }

        let mut plain = Outbound::new(Self::user_msg(&conn, "JOIN", vec![shown.clone()]), now);
        let mut extended = Outbound::new(
            Self::user_msg(
                &conn,
                "JOIN",
                vec![
                    shown.clone(),
                    conn.account.clone().unwrap_or_else(|| "*".into()),
                    conn.realname.clone(),
                ],
            ),
            now,
        );
        let mut away = conn
            .away
            .as_ref()
            .map(|text| Outbound::new(Self::user_msg(&conn, "AWAY", vec![text.clone()]), now));
        for member in self.members(&folded) {
            let Some(caps) = self.conns.get(&member).map(|c| c.caps) else {
                continue;
            };
            if caps & Cap::ExtendedJoin.bit() != 0 {
                self.deliver(member, &mut extended);
            } else {
                self.deliver(member, &mut plain);
            }
            if member != id
                && caps & Cap::AwayNotify.bit() != 0
                && let Some(away) = away.as_mut()
            {
                self.deliver(member, away);
            }
        }
        if !topic.is_empty() {
            self.numeric(id, "332", &[&shown, &topic]);
            self.numeric(id, "333", &[&shown, &topic_by, &topic_at.to_string()]);
        }
        self.send_names(id, &folded);
    }

    /// Leaves a channel the client is in.
    fn part(&mut self, id: ConnId, key: &str, reason: Option<&str>) {
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        let Some(shown) = self.channels.get(key).map(|c| c.name.clone()) else {
            return;
        };
        let mut params = vec![shown];
        if let Some(reason) = reason.filter(|r| !r.is_empty()) {
            params.push(truncate(reason, text::KICKLEN).to_string());
        }
        let mut out = Outbound::new(Self::user_msg(&conn, "PART", params), self.now);
        for member in self.members(key) {
            self.deliver(member, &mut out);
        }
        if let Some(channel) = self.channels.get_mut(key) {
            channel.members.remove(&id);
            channel.last_active = self.now;
        }
        self.dirty_channels.insert(key.to_string());
    }

    pub(super) fn cmd_part(&mut self, id: ConnId, msg: &Message) {
        let Some(list) = msg.param(0) else {
            self.numeric(id, "461", &["PART", "Not enough parameters"]);
            return;
        };
        for name in list.split(',').filter(|n| !n.is_empty()) {
            let key = fold(name);
            match self.channels.get(&key) {
                None => self.numeric(id, "403", &[name, "No such channel"]),
                Some(channel) if !channel.members.contains_key(&id) => {
                    self.numeric(id, "442", &[name, "You're not on that channel"]);
                }
                Some(_) => self.part(id, &key, msg.param(1)),
            }
        }
    }

    pub(super) fn send_names(&mut self, id: ConnId, key: &str) {
        let (Some(channel), Some(asker)) = (self.channels.get(key), self.conns.get(&id)) else {
            return;
        };
        let multi = asker.has(Cap::MultiPrefix);
        let hostmasks = asker.has(Cap::UserhostInNames);
        let member = channel.members.contains_key(&id) || asker.oper;
        let symbol = if channel.secret { "@" } else { "=" };
        let shown = channel.name.clone();
        let names: Vec<String> = channel
            .members
            .iter()
            .filter_map(|(member_id, status)| {
                let conn = self.conns.get(member_id)?;
                if !member && conn.invisible {
                    return None;
                }
                let name = if hostmasks {
                    conn.mask()
                } else {
                    conn.nick.clone()
                };
                Some(format!("{}{name}", status.prefix(multi)))
            })
            .collect();
        let mut line = String::new();
        let mut lines = Vec::new();
        for name in names {
            if !line.is_empty() && line.len() + name.len() > 380 {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&name);
        }
        if !line.is_empty() {
            lines.push(line);
        }
        for line in lines {
            self.numeric(id, "353", &[symbol, &shown, &line]);
        }
        self.numeric(id, "366", &[&shown, "End of /NAMES list"]);
    }

    pub(super) fn cmd_names(&mut self, id: ConnId, msg: &Message) {
        let Some(list) = msg.param(0) else {
            self.numeric(id, "366", &["*", "End of /NAMES list"]);
            return;
        };
        let oper = self.conns.get(&id).is_some_and(|c| c.oper);
        for name in list.split(',').filter(|n| !n.is_empty()).take(1) {
            let key = fold(name);
            let visible = self
                .channels
                .get(&key)
                .is_some_and(|c| !c.secret || c.members.contains_key(&id) || oper);
            if visible {
                self.send_names(id, &key);
            } else {
                self.numeric(id, "366", &[name, "End of /NAMES list"]);
            }
        }
    }

    pub(super) fn cmd_topic(&mut self, id: ConnId, msg: &Message) {
        let Some(name) = msg.param(0) else {
            self.numeric(id, "461", &["TOPIC", "Not enough parameters"]);
            return;
        };
        let key = fold(name);
        let Some(channel) = self.channels.get(&key) else {
            self.numeric(id, "403", &[name, "No such channel"]);
            return;
        };
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        let member = channel.members.get(&id).copied();
        let shown = channel.name.clone();
        let Some(new) = msg.param(1) else {
            if channel.secret && member.is_none() && !conn.oper {
                self.numeric(id, "442", &[&shown, "You're not on that channel"]);
            } else if channel.topic.is_empty() {
                self.numeric(id, "331", &[&shown, "No topic is set"]);
            } else {
                let (topic, by, at) = (
                    channel.topic.clone(),
                    channel.topic_by.clone(),
                    channel.topic_at.to_string(),
                );
                self.numeric(id, "332", &[&shown, &topic]);
                self.numeric(id, "333", &[&shown, &by, &at]);
            }
            return;
        };
        if member.is_none() && !conn.oper {
            self.numeric(id, "442", &[&shown, "You're not on that channel"]);
            return;
        }
        if channel.topic_lock && !member.is_some_and(|m| m.op) && !conn.oper {
            self.numeric(id, "482", &[&shown, "You're not channel operator"]);
            return;
        }
        let topic = truncate(new, text::TOPICLEN).to_string();
        if let Some(channel) = self.channels.get_mut(&key) {
            channel.topic = topic.clone();
            channel.topic_by = conn.nick.clone();
            channel.topic_at = self.now / 1000;
        }
        self.dirty_channels.insert(key.clone());
        let mut out = Outbound::new(Self::user_msg(&conn, "TOPIC", vec![shown, topic]), self.now);
        for member in self.members(&key) {
            self.deliver(member, &mut out);
        }
    }

    pub(super) fn cmd_list(&mut self, id: ConnId, msg: &Message) {
        let oper = self.conns.get(&id).is_some_and(|c| c.oper);
        let wanted: Option<Vec<String>> = msg
            .param(0)
            .filter(|p| p.starts_with('#'))
            .map(|p| p.split(',').map(fold).collect());
        let rows: Vec<(String, String, String)> = self
            .channels
            .iter()
            .filter(|(key, c)| {
                !c.members.is_empty()
                    && wanted.as_ref().is_none_or(|w| w.contains(key))
                    && (!c.secret || c.members.contains_key(&id) || oper)
            })
            .map(|(_, c)| (c.name.clone(), c.members.len().to_string(), c.topic.clone()))
            .collect();
        self.numeric(id, "321", &["Channel", "Users  Name"]);
        for (name, users, topic) in rows {
            self.numeric(id, "322", &[&name, &users, &topic]);
        }
        self.numeric(id, "323", &["End of /LIST"]);
    }

    pub(super) fn cmd_kick(&mut self, id: ConnId, msg: &Message) {
        let (Some(name), Some(targets)) = (msg.param(0), msg.param(1)) else {
            self.numeric(id, "461", &["KICK", "Not enough parameters"]);
            return;
        };
        let key = fold(name);
        let Some(channel) = self.channels.get(&key) else {
            self.numeric(id, "403", &[name, "No such channel"]);
            return;
        };
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        let shown = channel.name.clone();
        let member = channel.members.get(&id).copied();
        if member.is_none() && !conn.oper {
            self.numeric(id, "442", &[&shown, "You're not on that channel"]);
            return;
        }
        if !member.is_some_and(|m| m.op) && !conn.oper {
            self.numeric(id, "482", &[&shown, "You're not channel operator"]);
            return;
        }
        let reason = match msg.param(2) {
            Some(reason) if !reason.is_empty() => truncate(reason, text::KICKLEN).to_string(),
            _ => conn.nick.clone(),
        };
        for target in targets
            .split(',')
            .filter(|t| !t.is_empty())
            .take(MAX_TARGETS)
        {
            let Some(target_id) = self.nicks.get(&fold(target)).copied() else {
                self.numeric(id, "401", &[target, "No such nick/channel"]);
                continue;
            };
            if !self
                .channels
                .get(&key)
                .is_some_and(|c| c.members.contains_key(&target_id))
            {
                self.numeric(id, "441", &[target, &shown, "They aren't on that channel"]);
                continue;
            }
            let target_nick = self.conns[&target_id].nick.clone();
            let mut out = Outbound::new(
                Self::user_msg(
                    &conn,
                    "KICK",
                    vec![shown.clone(), target_nick, reason.clone()],
                ),
                self.now,
            );
            for member in self.members(&key) {
                self.deliver(member, &mut out);
            }
            if let Some(channel) = self.channels.get_mut(&key) {
                channel.members.remove(&target_id);
                channel.last_active = self.now;
            }
            self.dirty_channels.insert(key.clone());
        }
    }

    pub(super) fn cmd_invite(&mut self, id: ConnId, msg: &Message) {
        let (Some(nick), Some(name)) = (msg.param(0), msg.param(1)) else {
            self.numeric(id, "461", &["INVITE", "Not enough parameters"]);
            return;
        };
        let Some(target_id) = self.nicks.get(&fold(nick)).copied() else {
            self.numeric(id, "401", &[nick, "No such nick/channel"]);
            return;
        };
        let key = fold(name);
        let Some(channel) = self.channels.get(&key) else {
            self.numeric(id, "403", &[name, "No such channel"]);
            return;
        };
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        let shown = channel.name.clone();
        let member = channel.members.get(&id).copied();
        if member.is_none() && !conn.oper {
            self.numeric(id, "442", &[&shown, "You're not on that channel"]);
            return;
        }
        if channel.invite_only && !member.is_some_and(|m| m.op) && !conn.oper {
            self.numeric(id, "482", &[&shown, "You're not channel operator"]);
            return;
        }
        let target = self.conns[&target_id].clone();
        if channel.members.contains_key(&target_id) {
            self.numeric(id, "443", &[&target.nick, &shown, "is already on channel"]);
            return;
        }
        let ops: Vec<ConnId> = channel
            .members
            .iter()
            .filter(|(member_id, m)| m.op && **member_id != id)
            .map(|(member_id, _)| *member_id)
            .collect();
        if let Some(target) = self.conns.get_mut(&target_id)
            && !target.invites.contains(&key)
        {
            target.invites.push(key.clone());
            if target.invites.len() > MAX_INVITES {
                target.invites.remove(0);
            }
            self.dirty_conns.insert(target_id);
        }
        self.numeric(id, "341", &[&target.nick, &shown]);
        let mut out = Outbound::new(
            Self::user_msg(&conn, "INVITE", vec![target.nick.clone(), shown]),
            self.now,
        );
        self.deliver(target_id, &mut out);
        for op in ops {
            if self
                .conns
                .get(&op)
                .is_some_and(|c| c.has(Cap::InviteNotify))
            {
                self.deliver(op, &mut out);
            }
        }
        if let Some(away) = target.away {
            self.numeric(id, "301", &[&target.nick, &away]);
        }
    }

    // ---- Messages -------------------------------------------------------

    pub(super) fn cmd_message(&mut self, id: ConnId, msg: &Message) {
        let kind = msg.command.as_str();
        let notice = kind == "NOTICE";
        let tagmsg = kind == "TAGMSG";
        let Some(targets) = msg.param(0).filter(|t| !t.is_empty()) else {
            if !notice {
                self.numeric(id, "411", &[&format!("No recipient given ({kind})")]);
            }
            return;
        };
        let text = if tagmsg {
            None
        } else {
            match msg.param(1) {
                Some(text) if !text.is_empty() => Some(text.to_string()),
                _ => {
                    if !notice {
                        self.numeric(id, "412", &["No text to send"]);
                    }
                    return;
                }
            }
        };
        let Some(sender) = self.conns.get(&id).cloned() else {
            return;
        };
        let client_tags: Vec<Tag> = if sender.has(Cap::MessageTags) {
            msg.tags
                .iter()
                .filter(|t| t.key.starts_with('+'))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if tagmsg && client_tags.is_empty() {
            return;
        }
        for (count, target) in targets.split(',').filter(|t| !t.is_empty()).enumerate() {
            if count >= MAX_TARGETS {
                self.numeric(id, "407", &[target, "Too many recipients"]);
                break;
            }
            if target.starts_with('#') {
                self.message_channel(id, target, kind, text.as_deref(), &client_tags);
            } else {
                self.message_user(id, target, kind, text.as_deref(), &client_tags);
            }
        }
        if !tagmsg && let Some(conn) = self.conns.get_mut(&id) {
            conn.idle_since = self.now;
        }
    }

    fn message_channel(
        &mut self,
        id: ConnId,
        target: &str,
        kind: &str,
        text: Option<&str>,
        client_tags: &[Tag],
    ) {
        let notice = kind == "NOTICE";
        let key = fold(target);
        let Some(sender) = self.conns.get(&id).cloned() else {
            return;
        };
        let Some(channel) = self.channels.get(&key) else {
            if !notice {
                self.numeric(id, "403", &[target, "No such channel"]);
            }
            return;
        };
        let banned = channel
            .bans
            .iter()
            .any(|ban| mask_matches(&ban.mask, &sender.mask()));
        let may_speak = match channel.members.get(&id) {
            Some(m) => m.op || m.voice || (!channel.moderated && !banned),
            None => !channel.no_external && !channel.moderated && !banned,
        };
        let shown = channel.name.clone();
        let is_member = channel.members.contains_key(&id);
        if !may_speak && !sender.oper {
            if !notice {
                self.numeric(id, "404", &[&shown, "Cannot send to channel"]);
            }
            return;
        }
        let msgid = self.next_msgid();
        let mut params = vec![shown.clone()];
        params.extend(text.map(str::to_string));
        let mut out = Outbound::new(Self::user_msg(&sender, kind, params), self.now);
        out.msgid = Some(msgid.clone());
        out.client_tags = client_tags.to_vec();
        for member in self.members(&key) {
            let wants = self.conns.get(&member).is_some_and(|c| {
                (member != id || c.has(Cap::EchoMessage))
                    && (text.is_some() || c.has(Cap::MessageTags))
            });
            if wants {
                self.deliver(member, &mut out);
            }
        }
        if !is_member && sender.has(Cap::EchoMessage) {
            self.deliver(id, &mut out);
        }
        let Some(text) = text else {
            return;
        };
        let now = self.now;
        self.history.append(Entry {
            id: 0,
            target: key.clone(),
            msgid,
            time: now,
            source: sender.mask(),
            command: kind.to_string(),
            display_target: shown,
            text: text.to_string(),
            tags: tags_to_wire(client_tags),
        });
        if let Some(channel) = self.channels.get_mut(&key)
            && now - channel.last_active > 3_600_000
        {
            channel.last_active = now;
            self.dirty_channels.insert(key);
        }
    }

    fn message_user(
        &mut self,
        id: ConnId,
        target: &str,
        kind: &str,
        text: Option<&str>,
        client_tags: &[Tag],
    ) {
        let notice = kind == "NOTICE";
        let Some(target_id) = self
            .nicks
            .get(&fold(target))
            .copied()
            .filter(|t| self.conns.get(t).is_some_and(|c| c.registered))
        else {
            if !notice {
                self.numeric(id, "401", &[target, "No such nick/channel"]);
            }
            return;
        };
        let Some(sender) = self.conns.get(&id).cloned() else {
            return;
        };
        let recipient = self.conns[&target_id].clone();
        let mut params = vec![recipient.nick.clone()];
        params.extend(text.map(str::to_string));
        let mut out = Outbound::new(Self::user_msg(&sender, kind, params), self.now);
        out.msgid = Some(self.next_msgid());
        out.client_tags = client_tags.to_vec();
        if text.is_some() || recipient.has(Cap::MessageTags) {
            self.deliver(target_id, &mut out);
        }
        if target_id != id && sender.has(Cap::EchoMessage) {
            self.deliver(id, &mut out);
        }
        if !notice
            && text.is_some()
            && let Some(away) = recipient.away
        {
            self.numeric(id, "301", &[&recipient.nick, &away]);
        }
    }

    // ---- Users ----------------------------------------------------------

    pub(super) fn cmd_away(&mut self, id: ConnId, msg: &Message) {
        let away = msg
            .param(0)
            .filter(|t| !t.is_empty())
            .map(|t| truncate(t, text::AWAYLEN).to_string());
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.away = away.clone();
        let conn = conn.clone();
        self.dirty_conns.insert(id);
        if away.is_some() {
            self.numeric(id, "306", &["You have been marked as being away"]);
        } else {
            self.numeric(id, "305", &["You are no longer marked as being away"]);
        }
        let mut out = Outbound::new(
            Self::user_msg(&conn, "AWAY", away.into_iter().collect()),
            self.now,
        );
        for peer in self.peers(id) {
            if self
                .conns
                .get(&peer)
                .is_some_and(|c| c.has(Cap::AwayNotify))
            {
                self.deliver(peer, &mut out);
            }
        }
    }

    pub(super) fn cmd_setname(&mut self, id: ConnId, msg: &Message) {
        let realname = msg.param(0).unwrap_or("");
        if realname.is_empty() || realname.len() > text::REALNAMELEN {
            self.fail(
                id,
                "SETNAME",
                "INVALID_REALNAME",
                &[],
                "Realname is not valid",
            );
            return;
        }
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.realname = realname.to_string();
        let conn = conn.clone();
        self.dirty_conns.insert(id);
        let mut out = Outbound::new(
            Self::user_msg(&conn, "SETNAME", vec![realname.to_string()]),
            self.now,
        );
        let mut audience = self.peers(id);
        audience.push(id);
        for peer in audience {
            if self.conns.get(&peer).is_some_and(|c| c.has(Cap::Setname)) {
                self.deliver(peer, &mut out);
            }
        }
    }

    pub(super) fn cmd_who(&mut self, id: ConnId, msg: &Message) {
        let mask = msg.param(0).unwrap_or("*").to_string();
        let Some(asker) = self.conns.get(&id).cloned() else {
            return;
        };
        let server = self.config.server_name.clone();
        let mut rows: Vec<Vec<String>> = Vec::new();
        let row = |channel: &str, conn: &super::Conn, prefix: &str| {
            let mut flags = String::from(if conn.away.is_some() { "G" } else { "H" });
            if conn.oper {
                flags.push('*');
            }
            flags.push_str(prefix);
            vec![
                channel.to_string(),
                conn.user.clone(),
                conn.host.clone(),
                server.clone(),
                conn.nick.clone(),
                flags,
                format!("0 {}", conn.realname),
            ]
        };
        if mask.starts_with('#') {
            if let Some(channel) = self.channels.get(&fold(&mask)) {
                let member = channel.members.contains_key(&id) || asker.oper;
                if member || !channel.secret {
                    for (member_id, status) in &channel.members {
                        let Some(conn) = self.conns.get(member_id) else {
                            continue;
                        };
                        if !member && conn.invisible {
                            continue;
                        }
                        rows.push(row(
                            &channel.name,
                            conn,
                            status.prefix(asker.has(Cap::MultiPrefix)),
                        ));
                    }
                }
            }
        } else {
            let peers = self.peers(id);
            for conn in self.conns.values().filter(|c| c.registered) {
                let visible =
                    !conn.invisible || conn.id == id || asker.oper || peers.contains(&conn.id);
                if visible && mask_matches(&mask, &conn.nick) {
                    rows.push(row("*", conn, ""));
                }
            }
        }
        for row in rows {
            let params: Vec<&str> = row.iter().map(String::as_str).collect();
            self.numeric(id, "352", &params);
        }
        self.numeric(id, "315", &[&mask, "End of WHO list"]);
    }

    pub(super) fn cmd_whois(&mut self, id: ConnId, msg: &Message) {
        let Some(nick) = msg.param(1).or(msg.param(0)).filter(|n| !n.is_empty()) else {
            self.numeric(id, "431", &["No nickname given"]);
            return;
        };
        let nick = nick.split(',').next().unwrap_or(nick).to_string();
        let target = self
            .nicks
            .get(&fold(&nick))
            .and_then(|t| self.conns.get(t))
            .filter(|c| c.registered)
            .cloned();
        let Some(target) = target else {
            self.numeric(id, "401", &[&nick, "No such nick/channel"]);
            self.numeric(id, "318", &[&nick, "End of /WHOIS list"]);
            return;
        };
        let Some(asker) = self.conns.get(&id).cloned() else {
            return;
        };
        let channels: Vec<String> = self
            .channels
            .values()
            .filter_map(|c| {
                let status = c.members.get(&target.id)?;
                let visible =
                    !c.secret || c.members.contains_key(&id) || asker.oper || target.id == id;
                visible.then(|| format!("{}{}", status.prefix(asker.has(Cap::MultiPrefix)), c.name))
            })
            .collect();
        let shown = target.nick.clone();
        self.numeric(
            id,
            "311",
            &[&shown, &target.user, &target.host, "*", &target.realname],
        );
        if !channels.is_empty() {
            self.numeric(id, "319", &[&shown, &channels.join(" ")]);
        }
        let server = self.config.server_name.clone();
        let info = format!("{} network", self.config.network_name);
        self.numeric(id, "312", &[&shown, &server, &info]);
        if let Some(away) = &target.away {
            self.numeric(id, "301", &[&shown, away]);
        }
        if target.oper {
            self.numeric(id, "313", &[&shown, "is an IRC operator"]);
        }
        if let Some(account) = &target.account {
            self.numeric(id, "330", &[&shown, account, "is logged in as"]);
        }
        self.numeric(id, "671", &[&shown, "is using a secure connection"]);
        let idle = ((self.now - target.idle_since) / 1000).max(0).to_string();
        let signon = (target.connected_at / 1000).to_string();
        self.numeric(
            id,
            "317",
            &[&shown, &idle, &signon, "seconds idle, signon time"],
        );
        self.numeric(id, "318", &[&shown, "End of /WHOIS list"]);
    }

    pub(super) fn cmd_whowas(&mut self, id: ConnId, msg: &Message) {
        let nick = msg.param(0).unwrap_or("*").to_string();
        self.numeric(id, "406", &[&nick, "There was no such nickname"]);
        self.numeric(id, "369", &[&nick, "End of WHOWAS"]);
    }

    pub(super) fn cmd_ison(&mut self, id: ConnId, msg: &Message) {
        let online: Vec<String> = msg
            .params
            .iter()
            .flat_map(|p| p.split_whitespace())
            .filter_map(|nick| {
                let conn = self.conns.get(self.nicks.get(&fold(nick))?)?;
                conn.registered.then(|| conn.nick.clone())
            })
            .collect();
        self.numeric(id, "303", &[&online.join(" ")]);
    }

    pub(super) fn cmd_userhost(&mut self, id: ConnId, msg: &Message) {
        let replies: Vec<String> = msg
            .params
            .iter()
            .flat_map(|p| p.split_whitespace())
            .take(5)
            .filter_map(|nick| {
                let conn = self.conns.get(self.nicks.get(&fold(nick))?)?;
                conn.registered.then(|| {
                    format!(
                        "{}{}={}{}@{}",
                        conn.nick,
                        if conn.oper { "*" } else { "" },
                        if conn.away.is_some() { '-' } else { '+' },
                        conn.user,
                        conn.host
                    )
                })
            })
            .collect();
        self.numeric(id, "302", &[&replies.join(" ")]);
    }

    pub(super) fn cmd_version(&mut self, id: ConnId) {
        let version = self.config.version.clone();
        let server = self.config.server_name.clone();
        self.numeric(id, "351", &[&version, &server, "IRC over WebSocket"]);
        self.send_isupport(id);
    }

    pub(super) fn cmd_time(&mut self, id: ConnId) {
        let server = self.config.server_name.clone();
        let now = iso_time(self.now);
        self.numeric(id, "391", &[&server, &now]);
    }

    pub(super) fn cmd_oper(&mut self, id: ConnId, msg: &Message) {
        let (Some(name), Some(password)) = (msg.param(0), msg.param(1)) else {
            self.numeric(id, "461", &["OPER", "Not enough parameters"]);
            return;
        };
        let Some((oper_name, oper_password)) = self.config.oper.clone() else {
            self.numeric(id, "491", &["No O-lines for your host"]);
            return;
        };
        let name_ok = crate::auth::password_matches(name, &oper_name);
        if !(crate::auth::password_matches(password, &oper_password) && name_ok) {
            self.numeric(id, "464", &["Password incorrect"]);
            return;
        }
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.oper = true;
        let conn = conn.clone();
        self.dirty_conns.insert(id);
        self.numeric(id, "381", &["You are now an IRC operator"]);
        let mode = Self::user_msg(&conn, "MODE", vec![conn.nick.clone(), "+o".into()]);
        self.send(id, &mode);
        super::log_event("irc_oper", &conn.nick);
    }

    pub(super) fn cmd_kill(&mut self, id: ConnId, msg: &Message) {
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        if !conn.oper {
            self.numeric(
                id,
                "481",
                &["Permission Denied- You're not an IRC operator"],
            );
            return;
        }
        let Some(nick) = msg.param(0) else {
            self.numeric(id, "461", &["KILL", "Not enough parameters"]);
            return;
        };
        let Some(target_id) = self.nicks.get(&fold(nick)).copied() else {
            self.numeric(id, "401", &[nick, "No such nick/channel"]);
            return;
        };
        let reason = msg
            .param(1)
            .filter(|r| !r.is_empty())
            .unwrap_or("No reason");
        let reason = format!("Killed ({} ({}))", conn.nick, truncate(reason, 200));
        self.remove_conn(target_id, &reason, true);
    }

    // ---- Modes ----------------------------------------------------------

    pub(super) fn cmd_mode(&mut self, id: ConnId, msg: &Message) {
        let Some(target) = msg.param(0) else {
            self.numeric(id, "461", &["MODE", "Not enough parameters"]);
            return;
        };
        if target.starts_with('#') {
            let args: Vec<String> = msg.params[1..].to_vec();
            self.channel_mode(id, target, &args);
        } else {
            self.user_mode(id, target, msg.param(1));
        }
    }

    fn user_mode(&mut self, id: ConnId, target: &str, changes: Option<&str>) {
        let Some(target_id) = self.nicks.get(&fold(target)).copied() else {
            self.numeric(id, "401", &[target, "No such nick/channel"]);
            return;
        };
        if target_id != id {
            self.numeric(id, "502", &["Can't change mode for other users"]);
            return;
        }
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        let Some(changes) = changes else {
            let mut modes = String::from("+");
            if conn.invisible {
                modes.push('i');
            }
            if conn.oper {
                modes.push('o');
            }
            self.numeric(id, "221", &[&modes]);
            return;
        };
        let (mut sign, mut applied, mut unknown) = ('+', String::new(), false);
        let mut last_sign = None;
        for c in changes.chars() {
            match c {
                '+' | '-' => sign = c,
                'i' if conn.invisible != (sign == '+') => {
                    conn.invisible = sign == '+';
                    if last_sign != Some(sign) {
                        applied.push(sign);
                        last_sign = Some(sign);
                    }
                    applied.push('i');
                }
                // Operator status can be dropped but only OPER grants it.
                'o' if sign == '-' && conn.oper => {
                    conn.oper = false;
                    if last_sign != Some(sign) {
                        applied.push(sign);
                        last_sign = Some(sign);
                    }
                    applied.push('o');
                }
                'i' | 'o' => {}
                _ => unknown = true,
            }
        }
        let conn = conn.clone();
        if unknown {
            self.numeric(id, "501", &["Unknown MODE flag"]);
        }
        if !applied.is_empty() {
            self.dirty_conns.insert(id);
            let mode = Self::user_msg(&conn, "MODE", vec![conn.nick.clone(), applied]);
            self.send(id, &mode);
        }
    }

    fn channel_mode(&mut self, id: ConnId, name: &str, args: &[String]) {
        let key = fold(name);
        let Some(mut channel) = self.channels.get(&key).cloned() else {
            self.numeric(id, "403", &[name, "No such channel"]);
            return;
        };
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        let shown = channel.name.clone();
        let member = channel.members.get(&id).copied();
        let Some(changes) = args.first() else {
            if channel.secret && member.is_none() && !conn.oper {
                self.numeric(id, "442", &[&shown, "You're not on that channel"]);
                return;
            }
            let (letters, params) = channel.modes(member.is_some() || conn.oper);
            let mut reply = vec![shown.as_str(), letters.as_str()];
            reply.extend(params.iter().map(String::as_str));
            self.numeric(id, "324", &reply);
            let created = channel.created.to_string();
            self.numeric(id, "329", &[&shown, &created]);
            return;
        };
        let may_change = member.is_some_and(|m| m.op) || conn.oper;
        let mut params = args[1..].iter();
        let mut sign = '+';
        let mut applied: Vec<(char, char, Option<String>)> = Vec::new();
        let mut needs_op = false;
        let mut with_param = 0;
        for c in changes.chars() {
            let set = sign == '+';
            match c {
                '+' | '-' => sign = c,
                'b' => {
                    let Some(mask) = params.next() else {
                        let bans = channel.bans.clone();
                        for ban in bans {
                            self.numeric(
                                id,
                                "367",
                                &[&shown, &ban.mask, &ban.by, &ban.at.to_string()],
                            );
                        }
                        self.numeric(id, "368", &[&shown, "End of channel ban list"]);
                        continue;
                    };
                    if !may_change {
                        needs_op = true;
                        continue;
                    }
                    with_param += 1;
                    if with_param > MAX_MODES {
                        break;
                    }
                    let mask = normalize_mask(mask);
                    let existing = channel
                        .bans
                        .iter()
                        .position(|b| fold(&b.mask) == fold(&mask));
                    match (set, existing) {
                        (true, None) if channel.bans.len() < MAX_BANS => {
                            channel.bans.push(Ban {
                                mask: mask.clone(),
                                by: conn.nick.clone(),
                                at: self.now / 1000,
                            });
                            applied.push((sign, 'b', Some(mask)));
                        }
                        (false, Some(index)) => {
                            let ban = channel.bans.remove(index);
                            applied.push((sign, 'b', Some(ban.mask)));
                        }
                        _ => {}
                    }
                }
                'o' | 'v' => {
                    let Some(nick) = params.next() else {
                        continue;
                    };
                    if !may_change {
                        needs_op = true;
                        continue;
                    }
                    with_param += 1;
                    if with_param > MAX_MODES {
                        break;
                    }
                    let Some(target_id) = self.nicks.get(&fold(nick)).copied() else {
                        self.numeric(id, "401", &[nick, "No such nick/channel"]);
                        continue;
                    };
                    let Some(status) = channel.members.get_mut(&target_id) else {
                        self.numeric(id, "441", &[nick, &shown, "They aren't on that channel"]);
                        continue;
                    };
                    let flag = if c == 'o' {
                        &mut status.op
                    } else {
                        &mut status.voice
                    };
                    if *flag != set {
                        *flag = set;
                        let target_nick = self.conns[&target_id].nick.clone();
                        applied.push((sign, c, Some(target_nick)));
                    }
                }
                'k' => {
                    if !may_change {
                        needs_op = true;
                        params.next();
                        continue;
                    }
                    if set {
                        let Some(key) = params.next() else {
                            continue;
                        };
                        if !valid_key(key) {
                            self.numeric(id, "525", &[&shown, "Key is not well-formed"]);
                            continue;
                        }
                        channel.key = Some(key.clone());
                        applied.push(('+', 'k', Some(key.clone())));
                    } else {
                        params.next();
                        if channel.key.take().is_some() {
                            applied.push(('-', 'k', Some("*".into())));
                        }
                    }
                }
                'l' => {
                    if !may_change {
                        needs_op = true;
                        if set {
                            params.next();
                        }
                        continue;
                    }
                    if set {
                        let Some(limit) = params
                            .next()
                            .and_then(|v| v.parse::<u32>().ok())
                            .filter(|v| *v > 0)
                        else {
                            continue;
                        };
                        if channel.limit != Some(limit) {
                            channel.limit = Some(limit);
                            applied.push(('+', 'l', Some(limit.to_string())));
                        }
                    } else if channel.limit.take().is_some() {
                        applied.push(('-', 'l', None));
                    }
                }
                'i' | 'm' | 'n' | 's' | 't' => {
                    if !may_change {
                        needs_op = true;
                        continue;
                    }
                    let flag = match c {
                        'i' => &mut channel.invite_only,
                        'm' => &mut channel.moderated,
                        'n' => &mut channel.no_external,
                        's' => &mut channel.secret,
                        _ => &mut channel.topic_lock,
                    };
                    if *flag != set {
                        *flag = set;
                        applied.push((sign, c, None));
                    }
                }
                other => {
                    self.numeric(
                        id,
                        "472",
                        &[&other.to_string(), "is unknown mode char to me"],
                    );
                }
            }
        }
        if needs_op {
            self.numeric(id, "482", &[&shown, "You're not channel operator"]);
        }
        if applied.is_empty() {
            return;
        }
        self.channels.insert(key.clone(), channel);
        self.dirty_channels.insert(key.clone());
        let mut letters = String::new();
        let mut mode_params = Vec::new();
        let mut current = None;
        for (sign, mode, param) in applied {
            if current != Some(sign) {
                letters.push(sign);
                current = Some(sign);
            }
            letters.push(mode);
            mode_params.extend(param);
        }
        let mut params = vec![shown, letters];
        params.extend(mode_params);
        let mut out = Outbound::new(Self::user_msg(&conn, "MODE", params), self.now);
        for member in self.members(&key) {
            self.deliver(member, &mut out);
        }
    }

    // ---- History --------------------------------------------------------

    pub(super) fn cmd_chathistory(&mut self, id: ConnId, msg: &Message) {
        let sub = msg.param(0).unwrap_or("").to_ascii_uppercase();
        let invalid = |net: &mut Self, detail: &str| {
            let given = msg.param(0).unwrap_or("*").to_string();
            net.fail(id, "CHATHISTORY", "INVALID_PARAMS", &[&given], detail);
        };
        let parse_limit = |text: Option<&str>| {
            text.and_then(|t| t.parse::<usize>().ok())
                .filter(|n| *n > 0)
                .map(|n| n.min(HISTORY_LIMIT))
        };
        if sub == "TARGETS" {
            let (Some(Ref::Time(from)), Some(Ref::Time(to)), Some(limit)) = (
                msg.param(1).and_then(Ref::parse),
                msg.param(2).and_then(Ref::parse),
                parse_limit(msg.param(3)),
            ) else {
                invalid(self, "Invalid parameters");
                return;
            };
            self.history_targets(id, from.min(to), from.max(to), limit);
            return;
        }
        let (Some(target), Some(first)) = (msg.param(1), msg.param(2)) else {
            invalid(self, "Insufficient parameters");
            return;
        };
        let parsed = match sub.as_str() {
            "LATEST" if first == "*" => Some(Selector::Latest(None)),
            "LATEST" => Ref::parse(first).map(|r| Selector::Latest(Some(r))),
            "BEFORE" => Ref::parse(first).map(Selector::Before),
            "AFTER" => Ref::parse(first).map(Selector::After),
            "AROUND" => Ref::parse(first).map(Selector::Around),
            "BETWEEN" => Ref::parse(first)
                .zip(msg.param(3).and_then(Ref::parse))
                .map(|(a, b)| Selector::Between(a, b)),
            _ => {
                invalid(self, "Unknown command");
                return;
            }
        };
        let limit_index = if sub == "BETWEEN" { 4 } else { 3 };
        let (Some(selector), Some(limit)) = (parsed, parse_limit(msg.param(limit_index))) else {
            invalid(self, "Invalid parameters");
            return;
        };
        let key = fold(target);
        let entries = if target.starts_with('#') {
            let allowed = self
                .channels
                .get(&key)
                .is_some_and(|c| c.members.contains_key(&id));
            if !allowed {
                self.fail(
                    id,
                    "CHATHISTORY",
                    "INVALID_TARGET",
                    &[&sub, target],
                    "Messages could not be retrieved",
                );
                return;
            }
            history::select(self.history.as_ref(), &key, &selector, limit)
        } else {
            // Direct messages are not stored.
            Vec::new()
        };
        let shown = self
            .channels
            .get(&key)
            .map_or_else(|| target.to_string(), |c| c.name.clone());
        let complete = entries.len() < limit;
        self.send_history(id, &shown, entries, complete);
    }

    fn send_history(&mut self, id: ConnId, target: &str, entries: Vec<Entry>, complete: bool) {
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        let batch = self.open_batch(id, &conn, "chathistory", target, complete);
        for entry in entries {
            let mut msg = Message {
                tags: Vec::new(),
                source: Some(Source::parse(&entry.source)),
                command: entry.command.clone(),
                params: vec![entry.display_target.clone(), entry.text.clone()],
            };
            if let Some(batch) = &batch {
                msg.tags.push(super::tag("batch", batch));
            }
            if conn.has(Cap::ServerTime) {
                msg.tags.push(super::tag("time", &iso_time(entry.time)));
            }
            if conn.has(Cap::MessageTags) {
                msg.tags.push(super::tag("msgid", &entry.msgid));
                msg.tags.extend(tags_from_wire(&entry.tags));
            }
            self.send(id, &msg);
        }
        self.close_batch(id, batch);
    }

    fn history_targets(&mut self, id: ConnId, from: i64, to: i64, limit: usize) {
        let mut targets: Vec<(i64, String)> = self
            .channels
            .iter()
            .filter(|(_, c)| c.members.contains_key(&id))
            .filter_map(|(key, c)| {
                let time = self.history.latest_time(key)?;
                (time >= from && time <= to).then(|| (time, c.name.clone()))
            })
            .collect();
        targets.sort();
        targets.truncate(limit);
        let Some(conn) = self.conns.get(&id).cloned() else {
            return;
        };
        let batch = self.open_batch(id, &conn, "draft/chathistory-targets", "", false);
        for (time, name) in targets {
            let mut msg =
                self.server_msg("CHATHISTORY", vec!["TARGETS".into(), name, iso_time(time)]);
            if let Some(batch) = &batch {
                msg.tags.push(super::tag("batch", batch));
            }
            self.send(id, &msg);
        }
        self.close_batch(id, batch);
    }

    /// Starts a batch when the client supports batches; returns its reference.
    fn open_batch(
        &mut self,
        id: ConnId,
        conn: &super::Conn,
        kind: &str,
        param: &str,
        complete: bool,
    ) -> Option<String> {
        if !conn.has(Cap::Batch) {
            return None;
        }
        self.seq += 1;
        let reference = format!("b{:x}", self.seq);
        let mut params = vec![format!("+{reference}"), kind.to_string()];
        if !param.is_empty() {
            params.push(param.to_string());
        }
        let mut msg = self.server_msg("BATCH", params);
        if complete && conn.has(Cap::MessageTags) {
            msg.tags.push(Tag {
                key: "draft/chathistory-end".into(),
                value: None,
            });
        }
        self.send(id, &msg);
        Some(reference)
    }

    fn close_batch(&mut self, id: ConnId, batch: Option<String>) {
        if let Some(reference) = batch {
            let msg = self.server_msg("BATCH", vec![format!("-{reference}")]);
            self.send(id, &msg);
        }
    }
}

/// Client-only tags as stored with history: `+a=b;+c`.
fn tags_to_wire(tags: &[Tag]) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let msg = Message {
        tags: tags.to_vec(),
        source: None,
        command: "X".into(),
        params: Vec::new(),
    };
    let wire = msg.to_wire();
    wire.strip_prefix('@')
        .and_then(|rest| rest.strip_suffix(" X"))
        .unwrap_or("")
        .to_string()
}

fn tags_from_wire(stored: &str) -> Vec<Tag> {
    if stored.is_empty() {
        return Vec::new();
    }
    Message::parse(&format!("@{stored} X"))
        .map(|m| m.tags)
        .unwrap_or_default()
}
