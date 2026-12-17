use super::*;

const T0: i64 = 1_797_475_200_000;

fn config() -> Config {
    Config {
        server_name: "irc.test".into(),
        network_name: "ChatApp".into(),
        version: "chat-app-test".into(),
        created: "today".into(),
        motd: vec!["Hello there".into()],
        password: None,
        oper: Some(("admin".into(), "letmein".into())),
        max_per_address: 3,
        permanent_channels: vec![("#lobby".into(), "Welcome to the lobby".into())],
        history_days: 30,
    }
}

struct Harness {
    net: Network,
    now: i64,
    outbox: Vec<Action>,
}

impl Harness {
    fn new() -> Self {
        Self::with(config())
    }

    fn with(config: Config) -> Self {
        Self {
            net: Network::new(config, Box::new(MemoryHistory::default()), T0),
            now: T0,
            outbox: Vec::new(),
        }
    }

    fn connect(&mut self, id: ConnId) {
        let host = format!("h{id}.chatapp");
        self.net.connect(id, &host, false, self.now);
        self.pump();
    }

    fn line(&mut self, id: ConnId, line: &str) {
        self.net.handle_line(id, line, self.now);
        self.pump();
    }

    fn lines(&mut self, id: ConnId, lines: &[&str]) {
        for line in lines {
            self.line(id, line);
        }
    }

    fn pump(&mut self) {
        self.outbox.extend(self.net.take_actions());
    }

    /// Connects and registers a client without capabilities.
    fn user(&mut self, id: ConnId, nick: &str) {
        self.connect(id);
        self.lines(
            id,
            &[
                &format!("NICK {nick}"),
                &format!("USER {nick} 0 * :{nick} Real"),
            ],
        );
        self.sent(id);
    }

    /// Connects and registers a client with capabilities.
    fn user_with(&mut self, id: ConnId, nick: &str, caps: &str) {
        self.connect(id);
        self.lines(
            id,
            &[
                "CAP LS 302",
                &format!("NICK {nick}"),
                &format!("USER {nick} 0 * :{nick} Real"),
                &format!("CAP REQ :{caps}"),
                "CAP END",
            ],
        );
        let sent = self.sent(id);
        assert!(sent.iter().any(|l| l.contains(" 001 ")), "{sent:?}");
    }

    /// Lines sent to `id` since the last call.
    fn sent(&mut self, id: ConnId) -> Vec<String> {
        let mut mine = Vec::new();
        self.outbox.retain(|action| match action {
            Action::Send(to, line) if *to == id => {
                mine.push(line.clone());
                false
            }
            _ => true,
        });
        mine
    }

    fn closed(&mut self, id: ConnId) -> bool {
        let before = self.outbox.len();
        self.outbox.retain(|a| *a != Action::Close(id));
        before != self.outbox.len()
    }

    fn clear(&mut self) {
        self.outbox.clear();
    }
}

fn numerics(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|l| {
            let msg = Message::parse(l).ok()?;
            Some(msg.command)
        })
        .collect()
}

fn has(lines: &[String], needle: &str) -> bool {
    lines.iter().any(|l| l.contains(needle))
}

#[test]
fn registration_sends_the_welcome_burst() {
    let mut h = Harness::new();
    h.connect(1);
    h.lines(1, &["NICK alice", "USER alice 0 * :Alice Example"]);
    let sent = h.sent(1);
    let codes = numerics(&sent);
    for code in [
        "001", "002", "003", "004", "005", "251", "375", "372", "376",
    ] {
        assert!(
            codes.contains(&code.to_string()),
            "missing {code}: {sent:?}"
        );
    }
    assert_eq!(
        sent[0],
        ":irc.test 001 alice :Welcome to the ChatApp network, alice!~alice@h1.chatapp"
    );
    assert!(has(&sent, "CHATHISTORY=100"));
    assert!(has(&sent, "NETWORK=ChatApp"));
    assert_eq!(h.net.stats().users, 1);
    assert_eq!(h.net.max_users(), 1);
}

#[test]
fn commands_wait_for_registration() {
    let mut h = Harness::new();
    h.connect(1);
    h.line(1, "JOIN #a");
    assert_eq!(h.sent(1), [":irc.test 451 * :You have not registered"]);
    h.line(1, "PING :abc");
    assert_eq!(h.sent(1), [":irc.test PONG irc.test abc"]);
}

#[test]
fn capability_negotiation_holds_registration_until_cap_end() {
    let mut h = Harness::new();
    h.connect(1);
    h.line(1, "CAP LS 302");
    let ls = h.sent(1);
    assert_eq!(ls.len(), 1);
    assert!(ls[0].starts_with(":irc.test CAP * LS :"));
    assert!(ls[0].contains("draft/chathistory") && ls[0].contains("echo-message"));
    h.lines(1, &["NICK alice", "USER alice 0 * :A"]);
    assert!(h.sent(1).is_empty(), "registered before CAP END");
    h.line(1, "CAP REQ :server-time sasl");
    assert_eq!(h.sent(1), [":irc.test CAP alice NAK :server-time sasl"]);
    h.line(1, "CAP REQ :server-time echo-message");
    assert_eq!(
        h.sent(1),
        [":irc.test CAP alice ACK :server-time echo-message"]
    );
    h.line(1, "CAP LIST");
    assert_eq!(
        h.sent(1),
        [":irc.test CAP alice LIST :cap-notify echo-message server-time"]
    );
    h.line(1, "CAP END");
    assert!(has(&h.sent(1), " 001 alice "));
    h.line(1, "CAP REQ :-cap-notify");
    assert!(has(&h.sent(1), " NAK "));
}

#[test]
fn nicknames_are_checked_and_unique() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.connect(2);
    h.line(2, "NICK ALICE");
    assert_eq!(
        h.sent(2),
        [":irc.test 433 * ALICE :Nickname is already in use"]
    );
    h.line(2, "NICK 9lives");
    assert_eq!(h.sent(2), [":irc.test 432 * 9lives :Erroneous nickname"]);
    h.line(2, "NICK");
    assert_eq!(h.sent(2), [":irc.test 431 * :No nickname given"]);
    h.lines(2, &["NICK bob", "USER bob 0 * :Bob"]);
    assert!(has(&h.sent(2), " 001 bob "));
}

#[test]
fn a_server_password_is_enforced() {
    let mut cfg = config();
    cfg.password = Some("hunter2".into());
    let mut h = Harness::with(cfg);
    h.connect(1);
    h.lines(1, &["NICK alice", "USER alice 0 * :A"]);
    let sent = h.sent(1);
    assert!(has(&sent, " 464 "));
    assert!(has(&sent, "ERROR :Closing Link"));
    assert!(h.closed(1));

    h.connect(2);
    h.lines(2, &["PASS hunter2", "NICK bob", "USER bob 0 * :B"]);
    assert!(has(&h.sent(2), " 001 bob "));
}

#[test]
fn joining_creates_a_channel_and_hands_out_ops() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "JOIN #Rust");
    let sent = h.sent(1);
    assert_eq!(sent[0], ":alice!~alice@h1.chatapp JOIN #Rust");
    assert!(has(&sent, " 353 alice = #Rust :@alice"));
    assert!(has(&sent, " 366 alice #Rust :End of /NAMES list"));
    h.line(2, "JOIN #rust");
    assert_eq!(h.sent(1), [":bob!~bob@h2.chatapp JOIN #Rust"]);
    let bob = h.sent(2);
    assert!(has(&bob, " 353 bob = #Rust :@alice bob"), "{bob:?}");
    // Joining twice does nothing.
    h.line(2, "JOIN #RUST");
    assert!(h.sent(2).is_empty());
}

#[test]
fn extended_join_and_multi_prefix_names() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user_with(2, "bob", "extended-join multi-prefix userhost-in-names");
    h.line(2, "JOIN #a");
    h.sent(2);
    h.line(1, "JOIN #a");
    assert_eq!(
        h.sent(2),
        [":alice!~alice@h1.chatapp JOIN #a * :alice Real"]
    );
    h.line(2, "MODE #a +v bob");
    h.clear();
    h.line(2, "NAMES #a");
    let names = h.sent(2);
    assert!(
        has(&names, ":alice!~alice@h1.chatapp @+bob!~bob@h2.chatapp"),
        "{names:?}"
    );
}

#[test]
fn messages_reach_members_with_the_tags_they_asked_for() {
    let mut h = Harness::new();
    h.user_with(1, "alice", "server-time message-tags echo-message");
    h.user(2, "bob");
    h.line(1, "JOIN #a");
    h.line(2, "JOIN #a");
    h.clear();
    h.line(1, "@+draft/reply=x;+typing=active PRIVMSG #a :hello there");
    assert_eq!(
        h.sent(2),
        [":alice!~alice@h1.chatapp PRIVMSG #a :hello there"]
    );
    let echo = h.sent(1);
    assert_eq!(echo.len(), 1);
    let msg = Message::parse(&echo[0]).unwrap();
    assert_eq!(msg.tag("time"), Some("2026-12-17T02:40:00.000Z"));
    assert!(msg.tag("msgid").is_some());
    assert_eq!(msg.tag("+draft/reply"), Some("x"));
    assert_eq!(msg.params, ["#a", "hello there"]);

    // Without message-tags the client's own tags are dropped.
    h.line(2, "@+typing=active PRIVMSG #a :hi");
    assert_eq!(h.sent(1).len(), 1);
    assert!(!h.sent(1).iter().any(|l| l.contains("typing")));
}

#[test]
fn tagmsg_only_reaches_clients_that_understand_tags() {
    let mut h = Harness::new();
    h.user_with(1, "alice", "message-tags");
    h.user_with(2, "bob", "message-tags");
    h.user(3, "carol");
    for id in 1..=3 {
        h.line(id, "JOIN #a");
    }
    h.clear();
    h.line(1, "@+typing=active TAGMSG #a");
    let tagged = h.sent(2);
    assert_eq!(tagged.len(), 1);
    let msg = Message::parse(&tagged[0]).unwrap();
    assert_eq!(msg.command, "TAGMSG");
    assert_eq!(msg.tag("+typing"), Some("active"));
    assert!(msg.tag("msgid").is_some());
    assert!(h.sent(3).is_empty());
    assert!(h.sent(1).is_empty(), "no echo without echo-message");
}

#[test]
fn private_messages_and_away_replies() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(2, "AWAY :lunch");
    assert!(has(&h.sent(2), " 306 bob "));
    h.line(1, "PRIVMSG Bob :you there?");
    assert_eq!(
        h.sent(2),
        [":alice!~alice@h1.chatapp PRIVMSG bob :you there?"]
    );
    assert_eq!(h.sent(1), [":irc.test 301 alice bob :lunch"]);
    h.line(1, "NOTICE bob :fyi");
    assert_eq!(h.sent(1).len(), 0, "no away reply to a notice");
    h.line(1, "PRIVMSG nobody :hi");
    assert_eq!(
        h.sent(1),
        [":irc.test 401 alice nobody :No such nick/channel"]
    );
    h.line(1, "PRIVMSG bob :");
    assert!(has(&h.sent(1), " 412 "));
}

#[test]
fn channel_modes_control_who_may_speak() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.user(3, "carol");
    h.line(1, "JOIN #a");
    h.line(2, "JOIN #a");
    h.clear();
    h.line(3, "PRIVMSG #a :from outside");
    assert_eq!(
        h.sent(3),
        [":irc.test 404 carol #a :Cannot send to channel"]
    );
    h.line(1, "MODE #a +m");
    h.clear();
    h.line(2, "PRIVMSG #a :can I talk?");
    assert!(has(&h.sent(2), " 404 "));
    h.line(1, "MODE #a +v bob");
    h.clear();
    h.line(2, "PRIVMSG #a :now I can");
    assert_eq!(h.sent(1), [":bob!~bob@h2.chatapp PRIVMSG #a :now I can"]);
}

#[test]
fn parts_quits_and_lost_connections_are_announced() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.user(3, "carol");
    for id in 1..=3 {
        h.line(id, "JOIN #a");
    }
    h.clear();
    h.line(2, "PART #a :later");
    assert_eq!(h.sent(1), [":bob!~bob@h2.chatapp PART #a :later"]);
    assert_eq!(h.sent(2), [":bob!~bob@h2.chatapp PART #a :later"]);
    h.sent(3);
    h.line(3, "QUIT :bye");
    assert_eq!(h.sent(1), [":carol!~carol@h3.chatapp QUIT :Quit: bye"]);
    assert_eq!(h.sent(3), ["ERROR :Closing Link: h3.chatapp (Quit: bye)"]);
    assert!(h.closed(3));
    h.line(2, "JOIN #a");
    h.clear();
    h.net.disconnect(2, "Connection closed", h.now);
    h.pump();
    assert_eq!(h.sent(1), [":bob!~bob@h2.chatapp QUIT :Connection closed"]);
    assert!(!h.closed(2));
    // The nickname is free again.
    h.connect(4);
    h.lines(4, &["NICK bob", "USER bob 0 * :B"]);
    assert!(has(&h.sent(4), " 001 bob "));
}

#[test]
fn nickname_changes_reach_everyone_once() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "JOIN #a,#b");
    h.line(2, "JOIN #a,#b");
    h.clear();
    h.line(2, "NICK robert");
    assert_eq!(h.sent(1), [":bob!~bob@h2.chatapp NICK robert"]);
    assert_eq!(h.sent(2), [":bob!~bob@h2.chatapp NICK robert"]);
    h.line(1, "PRIVMSG bob :hi");
    assert!(has(&h.sent(1), " 401 "));
}

#[test]
fn topics_follow_the_topic_lock() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "JOIN #a");
    h.line(2, "JOIN #a");
    h.clear();
    h.line(2, "TOPIC #a :mine now");
    assert_eq!(
        h.sent(2),
        [":irc.test 482 bob #a :You're not channel operator"]
    );
    h.line(1, "TOPIC #a :Rust talk");
    assert_eq!(h.sent(2), [":alice!~alice@h1.chatapp TOPIC #a :Rust talk"]);
    h.line(2, "TOPIC #a");
    let sent = h.sent(2);
    assert_eq!(sent[0], ":irc.test 332 bob #a :Rust talk");
    assert_eq!(sent[1], format!(":irc.test 333 bob #a alice {}", T0 / 1000));
    h.user(3, "carol");
    h.line(3, "JOIN #a");
    assert!(has(&h.sent(3), " 332 carol #a :Rust talk"));
}

#[test]
fn keys_limits_bans_and_invitations() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "JOIN #a");
    h.line(1, "MODE #a +kl sesame 2");
    assert!(has(
        &h.sent(1),
        ":alice!~alice@h1.chatapp MODE #a +kl sesame 2"
    ));
    h.line(2, "JOIN #a");
    assert_eq!(
        h.sent(2),
        [":irc.test 475 bob #a :Cannot join channel (+k)"]
    );
    h.line(2, "JOIN #a sesame");
    assert!(has(&h.sent(2), "JOIN #a"));
    h.user(3, "carol");
    h.line(3, "JOIN #a sesame");
    assert_eq!(
        h.sent(3),
        [":irc.test 471 carol #a :Cannot join channel (+l)"]
    );
    h.line(1, "MODE #a -l+b carol");
    assert!(has(&h.sent(1), "MODE #a -l+b carol!*@*"));
    h.line(3, "JOIN #a sesame");
    assert_eq!(
        h.sent(3),
        [":irc.test 474 carol #a :Cannot join channel (+b)"]
    );
    h.line(1, "MODE #a +b");
    let bans = h.sent(1);
    assert!(has(&bans, " 367 alice #a carol!*@* alice "));
    assert!(has(&bans, " 368 alice #a "));
    h.line(1, "MODE #a +i");
    h.line(1, "INVITE carol #a");
    assert_eq!(h.sent(1).last().unwrap(), ":irc.test 341 alice carol #a");
    assert_eq!(h.sent(3), [":alice!~alice@h1.chatapp INVITE carol #a"]);
    h.line(3, "JOIN #a");
    assert!(has(&h.sent(3), ":carol!~carol@h3.chatapp JOIN #a"));
    h.line(2, "MODE #a -k");
    assert!(has(&h.sent(2), " 482 "));
    h.line(1, "MODE #a");
    assert!(has(&h.sent(1), " 324 alice #a +iknt sesame"));
}

#[test]
fn operators_can_kick() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "JOIN #a");
    h.line(2, "JOIN #a");
    h.clear();
    h.line(2, "KICK #a alice");
    assert!(has(&h.sent(2), " 482 "));
    h.line(1, "KICK #a bob :behave");
    assert_eq!(h.sent(2), [":alice!~alice@h1.chatapp KICK #a bob :behave"]);
    h.line(2, "PRIVMSG #a :still here?");
    assert!(has(&h.sent(2), " 404 "));
}

#[test]
fn who_whois_and_list() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "JOIN #a");
    h.line(1, "TOPIC #a :hello");
    h.line(2, "AWAY :gone");
    h.clear();
    h.line(2, "WHO #a");
    let who = h.sent(2);
    assert_eq!(
        who[0],
        ":irc.test 352 bob #a ~alice h1.chatapp irc.test alice H@ :0 alice Real"
    );
    assert_eq!(who[1], ":irc.test 315 bob #a :End of WHO list");
    h.line(1, "WHOIS bob");
    let whois = numerics(&h.sent(1));
    assert_eq!(whois, ["311", "312", "301", "671", "317", "318"]);
    h.line(2, "WHOIS alice");
    assert!(has(&h.sent(2), " 319 bob alice :@#a"));
    h.line(2, "LIST");
    let list = h.sent(2);
    assert!(has(&list, " 322 bob #a 1 :hello"));
    assert!(!has(&list, "#lobby"), "empty channels stay out of LIST");
    h.line(2, "WHOIS nobody");
    assert_eq!(numerics(&h.sent(2)), ["401", "318"]);
}

#[test]
fn away_changes_reach_peers_with_away_notify() {
    let mut h = Harness::new();
    h.user_with(1, "alice", "away-notify");
    h.user(2, "bob");
    h.user(3, "carol");
    for id in 1..=3 {
        h.line(id, "JOIN #a");
    }
    h.clear();
    h.line(2, "AWAY :brb");
    assert_eq!(h.sent(1), [":bob!~bob@h2.chatapp AWAY :brb"]);
    assert!(h.sent(3).is_empty());
    h.line(2, "AWAY");
    assert_eq!(h.sent(1), [":bob!~bob@h2.chatapp AWAY"]);
}

#[test]
fn chat_history_is_kept_for_members() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.line(1, "JOIN #a");
    for n in 1..=3 {
        h.now += 1000;
        h.line(1, &format!("PRIVMSG #a :message {n}"));
    }
    h.user_with(2, "bob", "batch server-time message-tags draft/chathistory");
    h.line(2, "CHATHISTORY LATEST #a * 2");
    assert!(has(&h.sent(2), "FAIL CHATHISTORY INVALID_TARGET LATEST #a"));
    h.line(2, "JOIN #a");
    h.clear();
    h.line(2, "CHATHISTORY LATEST #a * 2");
    let sent = h.sent(2);
    assert_eq!(sent.len(), 4, "{sent:?}");
    let open = Message::parse(&sent[0]).unwrap();
    assert_eq!(open.command, "BATCH");
    assert_eq!(open.params[1..], ["chathistory", "#a"]);
    assert!(open.tags.is_empty(), "more history exists");
    let reference = open.params[0].trim_start_matches('+').to_string();
    let second = Message::parse(&sent[1]).unwrap();
    assert_eq!(second.tag("batch"), Some(reference.as_str()));
    assert_eq!(second.params, ["#a", "message 2"]);
    assert_eq!(second.tag("time"), Some("2026-12-17T02:40:02.000Z"));
    let msgid = second.tag("msgid").unwrap().to_string();
    assert_eq!(Message::parse(&sent[2]).unwrap().params[1], "message 3");
    assert_eq!(sent[3], format!(":irc.test BATCH -{reference}"));

    h.line(2, &format!("CHATHISTORY BEFORE #a msgid={msgid} 10"));
    let before = h.sent(2);
    assert_eq!(before.len(), 3);
    assert!(before[0].starts_with("@draft/chathistory-end :irc.test BATCH +"));
    assert!(before[1].ends_with("PRIVMSG #a :message 1"));

    h.line(
        2,
        "CHATHISTORY TARGETS timestamp=2026-01-01T00:00:00Z timestamp=2027-01-01T00:00:00Z 5",
    );
    let targets = h.sent(2);
    assert!(has(
        &targets,
        "CHATHISTORY TARGETS #a 2026-12-17T02:40:03.000Z"
    ));

    h.line(2, "CHATHISTORY SIDEWAYS #a * 5");
    assert!(has(&h.sent(2), "FAIL CHATHISTORY INVALID_PARAMS SIDEWAYS"));
    h.line(2, "CHATHISTORY LATEST #a * 0");
    assert!(has(&h.sent(2), "FAIL CHATHISTORY INVALID_PARAMS"));
}

#[test]
fn history_without_batch_support_is_sent_plainly() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.line(1, "JOIN #a");
    h.line(1, "PRIVMSG #a ::) starts with a colon");
    h.clear();
    h.line(1, "CHATHISTORY LATEST #a * 5");
    assert_eq!(
        h.sent(1),
        [":alice!~alice@h1.chatapp PRIVMSG #a ::) starts with a colon"]
    );
}

#[test]
fn flooding_disconnects() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "JOIN #a");
    h.line(2, "JOIN #a");
    for n in 0..40 {
        h.line(2, &format!("PRIVMSG #a :spam {n}"));
    }
    assert!(h.closed(2));
    assert!(has(&h.sent(1), "QUIT :Excess Flood"));
    // Spread out over time, the same number of lines is fine.
    h.user(3, "carol");
    h.line(3, "JOIN #a");
    for n in 0..40 {
        h.now += 500;
        h.line(3, &format!("PRIVMSG #a :steady {n}"));
    }
    assert!(!h.closed(3));
}

#[test]
fn overlong_lines_are_refused() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.line(1, &format!("PRIVMSG #a :{}", "x".repeat(600)));
    assert_eq!(h.sent(1), [":irc.test 417 alice :Input line was too long"]);
}

#[test]
fn connections_per_address_are_limited() {
    let mut h = Harness::new();
    for id in 1..=4 {
        h.net.connect(id, "same.chatapp", false, h.now);
        h.pump();
    }
    assert!(!h.closed(3));
    assert!(h.closed(4));
    assert!(has(&h.sent(4), "Too many connections from your address"));
}

#[test]
fn the_network_survives_being_rebuilt_from_its_records() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.user(3, "carol");
    h.line(1, "JOIN #a");
    h.line(2, "JOIN #a");
    h.line(3, "JOIN #a");
    h.line(1, "TOPIC #a :kept");
    let dirty = h.net.take_dirty();
    assert!(dirty.conns.contains(&1));
    assert_eq!(dirty.channels, ["#a", "#lobby"]);
    let conns: Vec<Conn> = [1, 2]
        .iter()
        .map(|id| {
            serde_json::from_str(&serde_json::to_string(h.net.conn(*id).unwrap()).unwrap()).unwrap()
        })
        .collect();
    let channel: Channel =
        serde_json::from_str(&serde_json::to_string(h.net.channel("#a").unwrap()).unwrap())
            .unwrap();
    // Carol's connection went away while the server slept.
    let mut h2 = Harness {
        net: Network::restore(
            config(),
            Box::new(MemoryHistory::default()),
            conns,
            vec![channel],
            2,
            T0,
        ),
        now: T0,
        outbox: Vec::new(),
    };
    assert_eq!(h2.net.take_dirty().channels, ["#a", "#lobby"]);
    h2.line(2, "NAMES #a");
    assert!(has(&h2.sent(2), " 353 bob = #a :@alice bob"));
    h2.line(1, "PRIVMSG #a :still here");
    assert_eq!(
        h2.sent(2),
        [":alice!~alice@h1.chatapp PRIVMSG #a :still here"]
    );
    h2.connect(9);
    h2.line(9, "NICK alice");
    assert!(has(&h2.sent(9), " 433 "));
    h2.line(9, "NICK carol");
    assert!(h2.sent(9).is_empty());
}

#[test]
fn silent_clients_are_pinged_and_dropped() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.connect(3);
    h.now += PING_AFTER_MS + 1000;
    h.net.tick(h.now);
    h.pump();
    assert_eq!(h.sent(1), ["PING irc.test"]);
    assert!(h.closed(3));
    assert!(has(&h.sent(3), "Registration timed out"));
    h.line(2, "PONG irc.test");
    h.now += PING_TIMEOUT_MS - PING_AFTER_MS;
    h.net.tick(h.now);
    h.pump();
    assert!(h.closed(1));
    assert!(has(&h.sent(1), "Ping timeout: 301 seconds"));
    assert!(!h.closed(2));
}

#[test]
fn permanent_channels_keep_their_topic_and_give_no_free_ops() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.line(1, "JOIN #lobby");
    let sent = h.sent(1);
    assert!(has(&sent, " 332 alice #lobby :Welcome to the lobby"));
    assert!(has(&sent, " 353 alice = #lobby :alice"));
    h.line(1, "PART #lobby");
    h.now += CHANNEL_MEMORY_MS * 2;
    h.net.tick(h.now);
    assert!(h.net.channel("#lobby").is_some());
}

#[test]
fn empty_channels_are_remembered_for_a_while() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.line(1, "JOIN #a");
    h.line(1, "TOPIC #a :remember me");
    h.line(1, "PART #a");
    h.net.take_dirty();
    h.user(2, "bob");
    h.line(2, "JOIN #a");
    let sent = h.sent(2);
    assert!(has(&sent, " 332 bob #a :remember me"));
    assert!(has(&sent, " 353 bob = #a :@bob"));
    h.line(2, "PART #a");
    h.now += CHANNEL_MEMORY_MS + 1;
    h.net.tick(h.now);
    assert!(h.net.channel("#a").is_none());
    assert!(h.net.take_dirty().channels.contains(&"#a".to_string()));
}

#[test]
fn operators_can_kill_and_override() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(2, "JOIN #b");
    h.line(1, "OPER admin wrong");
    assert_eq!(h.sent(1), [":irc.test 464 alice :Password incorrect"]);
    h.line(1, "KILL bob :spam");
    assert!(has(&h.sent(1), " 481 "));
    h.line(1, "OPER admin letmein");
    let sent = h.sent(1);
    assert_eq!(sent[0], ":irc.test 381 alice :You are now an IRC operator");
    assert_eq!(sent[1], ":alice!~alice@h1.chatapp MODE alice +o");
    h.line(1, "MODE #b +s");
    assert!(has(&h.sent(2), "MODE #b +s"));
    h.line(1, "KILL bob :spam");
    assert!(h.closed(2));
    assert!(has(&h.sent(2), "Killed (alice (spam))"));
    h.line(1, "MODE alice -o");
    assert_eq!(h.sent(1), [":alice!~alice@h1.chatapp MODE alice -o"]);
}

#[test]
fn user_modes() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user(2, "bob");
    h.line(1, "MODE alice +ix");
    let sent = h.sent(1);
    assert_eq!(sent[0], ":irc.test 501 alice :Unknown MODE flag");
    assert_eq!(sent[1], ":alice!~alice@h1.chatapp MODE alice +i");
    h.line(1, "MODE alice");
    assert_eq!(h.sent(1), [":irc.test 221 alice +i"]);
    h.line(1, "MODE bob +i");
    assert!(has(&h.sent(1), " 502 "));
    h.line(2, "WHO alice");
    assert_eq!(numerics(&h.sent(2)), ["315"], "invisible users stay hidden");
    h.line(1, "MODE alice +o");
    assert!(h.sent(1).is_empty(), "OPER is the only way to +o");
}

#[test]
fn ison_userhost_setname_time_and_unknown_commands() {
    let mut h = Harness::new();
    h.user(1, "alice");
    h.user_with(2, "bob", "setname");
    h.line(1, "ISON bob nobody Alice");
    assert_eq!(h.sent(1), [":irc.test 303 alice :bob alice"]);
    h.line(1, "USERHOST bob");
    assert_eq!(h.sent(1), [":irc.test 302 alice :bob=+~bob@h2.chatapp"]);
    h.line(2, "SETNAME :Robert Example");
    assert_eq!(h.sent(2), [":bob!~bob@h2.chatapp SETNAME :Robert Example"]);
    h.line(1, "TIME");
    assert_eq!(
        h.sent(1),
        [":irc.test 391 alice irc.test :2026-12-17T02:40:00.000Z"]
    );
    h.line(1, "FROBNICATE");
    assert_eq!(
        h.sent(1),
        [":irc.test 421 alice FROBNICATE :Unknown command"]
    );
}
