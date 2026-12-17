//! What the user types: plain text, `/commands`, nickname completion and
//! splitting long messages to fit the protocol's line limit.

use crate::irc::{CaseMapping, ISupport, Message, ctcp};
use crate::model::BufferKind;
use crate::net::ChannelJoin;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SayKind {
    Message,
    Action,
    Notice,
}

/// What the interface should do with a line the user typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Send this message to the server as it is.
    Send(Message),
    /// Send text to a channel or user, splitting it as needed, and show it.
    Say {
        target: String,
        text: String,
        kind: SayKind,
    },
    Join(Vec<ChannelJoin>),
    OpenQuery(String),
    Close,
    Clear,
    Connect,
    Disconnect(Option<String>),
    Reconnect,
    Info(String),
    Error(String),
    /// Summarize the conversation: the last `n` messages, or what is unread.
    Summarize(Option<usize>),
    /// Translate `text` into `language` for sending, or, without text, the
    /// last message from someone else into `language` (or your own language).
    Translate {
        language: Option<String>,
        text: Option<String>,
    },
    /// Ask the assistant.
    Ask(String),
}

/// The buffer the user typed in.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub kind: BufferKind,
    /// Channel name or nickname; for the server buffer, the network name.
    pub name: &'a str,
    pub isupport: &'a ISupport,
}

/// The commands, with their arguments and what they do.
pub const COMMANDS: &[(&str, &str, &str)] = &[
    (
        "join",
        "<#channel>[,<#channel>] [key]",
        "Join one or more channels",
    ),
    (
        "part",
        "[#channel] [reason]",
        "Leave a channel, the current one by default",
    ),
    ("msg", "<nick or #channel> <text>", "Send a private message"),
    ("query", "<nick> [text]", "Open a private conversation"),
    ("me", "<action>", "Describe what you are doing"),
    ("notice", "<target> <text>", "Send a notice"),
    ("nick", "<new nickname>", "Change your nickname"),
    (
        "topic",
        "[#channel] [new topic]",
        "Show or change the channel topic",
    ),
    ("whois", "<nick>", "Show information about a user"),
    ("away", "[message]", "Mark yourself as away"),
    ("back", "", "Mark yourself as back"),
    ("invite", "<nick> [#channel]", "Invite someone to a channel"),
    (
        "kick",
        "[#channel] <nick> [reason]",
        "Remove someone from a channel",
    ),
    ("mode", "[target] <modes>", "Change channel or user modes"),
    (
        "ctcp",
        "<nick> <command> [arguments]",
        "Send a CTCP request",
    ),
    ("names", "[#channel]", "List the users in a channel"),
    ("list", "[filter]", "List the channels on the server"),
    ("quote", "<raw command>", "Send a raw IRC command"),
    ("clear", "", "Clear the messages in this window"),
    ("close", "", "Leave the channel or close the conversation"),
    ("connect", "", "Connect to this network"),
    ("disconnect", "[reason]", "Disconnect from this network"),
    ("reconnect", "", "Reconnect to this network"),
    (
        "summary",
        "[number of messages]",
        "Summarize what you missed (cloud)",
    ),
    (
        "translate",
        "[language] [text]",
        "Translate the last message, or your text before sending (cloud)",
    ),
    (
        "ai",
        "<question>",
        "Ask the assistant, with this conversation as context (cloud)",
    ),
    ("help", "", "Show this list"),
];

/// Turns a typed line into actions. Commands start with `/`; `//text` sends
/// text that starts with a slash. Unknown commands go to the server as they
/// are, so `/motd` or `/ns identify …` work.
pub fn plan(input: &str, ctx: &Context) -> Vec<Action> {
    let input = input.trim_end_matches(['\r', '\n']);
    if input.trim().is_empty() {
        return Vec::new();
    }
    match input.strip_prefix('/') {
        Some(rest) if rest.starts_with('/') => say(ctx, rest, SayKind::Message),
        Some(rest) if !rest.is_empty() && !rest.starts_with(' ') => {
            let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
            command(&name.to_ascii_lowercase(), args.trim(), ctx)
        }
        _ => say(ctx, input, SayKind::Message),
    }
}

fn say(ctx: &Context, text: &str, kind: SayKind) -> Vec<Action> {
    match ctx.kind {
        BufferKind::Server => vec![Action::Error(
            "Messages can't be sent here. Join a channel with /join #channel, or write to someone with /msg nick text."
                .into(),
        )],
        BufferKind::Channel | BufferKind::Query => vec![Action::Say {
            target: ctx.name.to_string(),
            text: text.to_string(),
            kind,
        }],
    }
}

fn command(name: &str, args: &str, ctx: &Context) -> Vec<Action> {
    let mut words = args.split_whitespace();
    match name {
        "join" | "j" => {
            let Some(channels) = words.next() else {
                return usage("join");
            };
            let keys: Vec<&str> = words
                .next()
                .map(|keys| keys.split(',').collect())
                .unwrap_or_default();
            let joins: Vec<ChannelJoin> = channels
                .split(',')
                .filter(|channel| !channel.is_empty())
                .enumerate()
                .map(|(index, channel)| ChannelJoin {
                    name: normalize_channel(channel, ctx.isupport),
                    key: keys
                        .get(index)
                        .filter(|key| !key.is_empty())
                        .map(|key| (*key).to_string()),
                })
                .collect();
            if joins.is_empty() {
                usage("join")
            } else {
                vec![Action::Join(joins)]
            }
        }
        "part" | "leave" => match split_channel_arg(args, ctx) {
            (Some(channel), reason) => {
                let mut params = vec![channel.as_str()];
                params.extend(reason);
                vec![Action::Send(Message::new("PART", &params))]
            }
            (None, _) => vec![Action::Error(
                "Use /part #channel, or type it in a channel.".into(),
            )],
        },
        "msg" | "m" | "notice" => {
            let kind = if name == "notice" {
                SayKind::Notice
            } else {
                SayKind::Message
            };
            match split_first(args) {
                (Some(target), Some(text)) => vec![Action::Say {
                    target: target.to_string(),
                    text: text.to_string(),
                    kind,
                }],
                _ => usage(if name == "notice" { "notice" } else { "msg" }),
            }
        }
        "query" | "q" => match split_first(args) {
            (Some(nick), text) => {
                let mut actions = vec![Action::OpenQuery(nick.to_string())];
                if let Some(text) = text {
                    actions.push(Action::Say {
                        target: nick.to_string(),
                        text: text.to_string(),
                        kind: SayKind::Message,
                    });
                }
                actions
            }
            (None, _) => usage("query"),
        },
        "me" => {
            if args.is_empty() {
                usage("me")
            } else {
                say(ctx, args, SayKind::Action)
            }
        }
        "nick" => match words.next() {
            Some(nick) => vec![Action::Send(Message::new("NICK", &[nick]))],
            None => usage("nick"),
        },
        "topic" => match split_channel_arg(args, ctx) {
            (Some(channel), Some(topic)) => {
                vec![Action::Send(Message::new("TOPIC", &[&channel, topic]))]
            }
            (Some(channel), None) => vec![Action::Send(Message::new("TOPIC", &[&channel]))],
            (None, _) => vec![Action::Error(
                "Use /topic #channel [new topic], or type it in a channel.".into(),
            )],
        },
        "whois" | "wi" => {
            let nick = words
                .next()
                .or((ctx.kind == BufferKind::Query).then_some(ctx.name));
            match nick {
                Some(nick) => vec![Action::Send(Message::new("WHOIS", &[nick]))],
                None => usage("whois"),
            }
        }
        "away" => {
            let reason = if args.is_empty() { "Away" } else { args };
            vec![Action::Send(Message::new("AWAY", &[reason]))]
        }
        "back" => vec![Action::Send(Message::new("AWAY", &[]))],
        "invite" => {
            let Some(nick) = words.next() else {
                return usage("invite");
            };
            match words
                .next()
                .map(str::to_string)
                .or_else(|| current_channel(ctx))
            {
                Some(channel) => vec![Action::Send(Message::new("INVITE", &[nick, &channel]))],
                None => usage("invite"),
            }
        }
        "kick" => {
            let (Some(channel), Some(rest)) = split_channel_arg(args, ctx) else {
                return usage("kick");
            };
            let (nick, reason) = split_first(rest);
            let Some(nick) = nick else {
                return usage("kick");
            };
            let mut params = vec![channel.as_str(), nick];
            params.extend(reason);
            vec![Action::Send(Message::new("KICK", &params))]
        }
        "mode" => {
            if args.is_empty() {
                match current_channel(ctx) {
                    Some(channel) => vec![Action::Send(Message::new("MODE", &[&channel]))],
                    None => usage("mode"),
                }
            } else if args.starts_with(['+', '-']) {
                match current_channel(ctx) {
                    Some(channel) => raw(&format!("MODE {channel} {args}"), "mode"),
                    None => usage("mode"),
                }
            } else {
                raw(&format!("MODE {args}"), "mode")
            }
        }
        "ctcp" => {
            let (Some(target), Some(request)) = (words.next(), words.next()) else {
                return usage("ctcp");
            };
            let rest: Vec<&str> = words.collect();
            let text = ctcp::encode(&request.to_ascii_uppercase(), &rest.join(" "));
            vec![Action::Send(Message::privmsg(target, &text))]
        }
        "names" => match words
            .next()
            .map(str::to_string)
            .or_else(|| current_channel(ctx))
        {
            Some(channel) => vec![Action::Send(Message::new("NAMES", &[&channel]))],
            None => usage("names"),
        },
        "list" => {
            if args.is_empty() {
                vec![Action::Send(Message::new("LIST", &[]))]
            } else {
                vec![Action::Send(Message::new("LIST", &[args]))]
            }
        }
        "quote" | "raw" => {
            if args.is_empty() {
                usage("quote")
            } else {
                raw(args, "quote")
            }
        }
        "clear" => vec![Action::Clear],
        "close" | "wc" => vec![Action::Close],
        "connect" | "server" => vec![Action::Connect],
        "disconnect" | "quit" => vec![Action::Disconnect(
            (!args.is_empty()).then(|| args.to_string()),
        )],
        "reconnect" => vec![Action::Reconnect],
        "summary" | "catchup" => match words.next() {
            None => vec![Action::Summarize(None)],
            Some(count) => match count.parse::<usize>() {
                Ok(count) if count > 0 => vec![Action::Summarize(Some(count.min(500)))],
                _ => usage("summary"),
            },
        },
        "translate" | "tr" => match split_first(args) {
            (None, _) => vec![Action::Translate {
                language: None,
                text: None,
            }],
            (Some(language), text) => vec![Action::Translate {
                language: Some(language.to_string()),
                text: text.map(str::to_string),
            }],
        },
        "ai" | "ask" => {
            if args.is_empty() {
                usage("ai")
            } else {
                vec![Action::Ask(args.to_string())]
            }
        }
        "help" => help(),
        other => raw(&format!("{} {args}", other.to_ascii_uppercase()), "quote"),
    }
}

fn help() -> Vec<Action> {
    let mut actions = vec![Action::Info("Commands:".into())];
    for (name, args, description) in COMMANDS {
        let usage = if args.is_empty() {
            format!("/{name}")
        } else {
            format!("/{name} {args}")
        };
        actions.push(Action::Info(format!("{usage} — {description}")));
    }
    actions.push(Action::Info(
        "Other commands, such as /motd or /ns, are sent to the server as they are.".into(),
    ));
    actions
}

fn usage(name: &str) -> Vec<Action> {
    let args = COMMANDS
        .iter()
        .find(|(command, _, _)| *command == name)
        .map_or("", |(_, args, _)| *args);
    vec![Action::Error(
        format!("Usage: /{name} {args}").trim_end().to_string(),
    )]
}

fn raw(line: &str, command: &str) -> Vec<Action> {
    match Message::parse(line.trim()) {
        Ok(msg) => vec![Action::Send(msg)],
        Err(_) => usage(command),
    }
}

/// The first word and the rest of the text.
fn split_first(args: &str) -> (Option<&str>, Option<&str>) {
    let args = args.trim();
    if args.is_empty() {
        return (None, None);
    }
    match args.split_once(' ') {
        Some((first, rest)) => {
            let rest = rest.trim();
            (Some(first), (!rest.is_empty()).then_some(rest))
        }
        None => (Some(args), None),
    }
}

/// An optional leading channel name, defaulting to the current channel, and
/// the rest of the text.
fn split_channel_arg<'a>(args: &'a str, ctx: &Context) -> (Option<String>, Option<&'a str>) {
    match split_first(args) {
        (Some(first), rest) if ctx.isupport.is_channel(first) => (Some(first.to_string()), rest),
        _ => (
            current_channel(ctx),
            Some(args.trim()).filter(|rest| !rest.is_empty()),
        ),
    }
}

fn current_channel(ctx: &Context) -> Option<String> {
    (ctx.kind == BufferKind::Channel).then(|| ctx.name.to_string())
}

/// Adds `#` to channel names typed without a channel prefix.
fn normalize_channel(name: &str, isupport: &ISupport) -> String {
    if isupport.is_channel(name) || isupport.chantypes.is_empty() {
        name.to_string()
    } else {
        format!("#{name}")
    }
}

/// The most text bytes one PRIVMSG or NOTICE can carry so the whole line,
/// as other users receive it, stays within 512 bytes.
pub fn max_text_bytes(nick: &str, userhost: Option<&str>, target: &str, kind: SayKind) -> usize {
    // ":nick!user@host " — without a known user@host, assume the longest usual one.
    let source = 1 + nick.len() + 1 + userhost.map_or(75, str::len) + 1;
    let command = if kind == SayKind::Notice { 6 } else { 7 };
    // "PRIVMSG #target :"
    let header = command + 1 + target.len() + 2;
    let action = if kind == SayKind::Action { 9 } else { 0 };
    512usize
        .saturating_sub(2 + source + header + action)
        .max(32)
}

/// Splits text into lines of at most `max_bytes` bytes, breaking at spaces
/// where possible and never inside a character. Every line break starts a new
/// message; empty lines are dropped.
pub fn split_text(text: &str, max_bytes: usize) -> Vec<String> {
    let max_bytes = max_bytes.max(16);
    let mut out = Vec::new();
    for line in text.split('\n') {
        let line = line.replace(['\r', '\0'], "");
        let mut rest = line.as_str();
        while rest.len() > max_bytes {
            let mut cut = max_bytes;
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            if let Some(space) = rest[..cut].rfind(' ').filter(|&space| space >= cut / 2) {
                cut = space;
            }
            out.push(rest[..cut].to_string());
            rest = rest[cut..].trim_start_matches(' ');
        }
        if !rest.is_empty() {
            out.push(rest.to_string());
        }
    }
    out
}

/// Character offset where the word that ends at `cursor` begins.
pub fn word_start(text: &str, cursor: usize) -> usize {
    let chars: Vec<char> = text.chars().take(cursor).collect();
    chars
        .iter()
        .rposition(|c| c.is_whitespace())
        .map_or(0, |space| space + 1)
}

/// Replaces the characters `start..end` of `text` with `replacement`. Returns
/// the new text and the cursor position after the replacement.
pub fn replace_range(text: &str, start: usize, end: usize, replacement: &str) -> (String, usize) {
    let before: String = text.chars().take(start).collect();
    let after: String = text.chars().skip(end).collect();
    let cursor = start + replacement.chars().count();
    (format!("{before}{replacement}{after}"), cursor)
}

/// Completions for `prefix`, best first. `nicks` should list recent speakers
/// first. A nickname at the start of the line gets ": " after it.
pub fn completions(
    prefix: &str,
    at_line_start: bool,
    nicks: &[&str],
    channels: &[&str],
    isupport: &ISupport,
) -> Vec<String> {
    if prefix.is_empty() {
        return Vec::new();
    }
    let casemapping: CaseMapping = isupport.casemapping;
    let folded = casemapping.fold(prefix);
    let mut out: Vec<String> = Vec::new();
    let mut push = |candidate: String| {
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    };
    if at_line_start && prefix.starts_with('/') {
        let name = prefix[1..].to_ascii_lowercase();
        for (command, _, _) in COMMANDS {
            if command.starts_with(&name) {
                push(format!("/{command} "));
            }
        }
        return out;
    }
    if isupport.is_channel(prefix) {
        for channel in channels {
            if casemapping.fold(channel).starts_with(&folded) {
                push(format!("{channel} "));
            }
        }
        return out;
    }
    let suffix = if at_line_start { ": " } else { " " };
    for nick in nicks {
        if casemapping.fold(nick).starts_with(&folded) {
            push(format!("{nick}{suffix}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel_ctx(isupport: &ISupport) -> Context<'_> {
        Context {
            kind: BufferKind::Channel,
            name: "#rust",
            isupport,
        }
    }

    fn sent(actions: &[Action]) -> Vec<String> {
        actions
            .iter()
            .filter_map(|action| match action {
                Action::Send(msg) => Some(msg.to_wire()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn plain_text_is_said_to_the_current_target() {
        let isupport = ISupport::default();
        assert_eq!(
            plan("hello there", &channel_ctx(&isupport)),
            [Action::Say {
                target: "#rust".into(),
                text: "hello there".into(),
                kind: SayKind::Message
            }]
        );
        assert_eq!(
            plan("//not a command", &channel_ctx(&isupport)),
            [Action::Say {
                target: "#rust".into(),
                text: "/not a command".into(),
                kind: SayKind::Message
            }]
        );
        assert!(plan("   ", &channel_ctx(&isupport)).is_empty());
    }

    #[test]
    fn server_buffer_refuses_plain_text() {
        let isupport = ISupport::default();
        let ctx = Context {
            kind: BufferKind::Server,
            name: "Example",
            isupport: &isupport,
        };
        assert!(matches!(plan("hello", &ctx)[..], [Action::Error(_)]));
        assert!(matches!(plan("/me waves", &ctx)[..], [Action::Error(_)]));
    }

    #[test]
    fn me_sends_an_action() {
        let isupport = ISupport::default();
        assert_eq!(
            plan("/me waves", &channel_ctx(&isupport)),
            [Action::Say {
                target: "#rust".into(),
                text: "waves".into(),
                kind: SayKind::Action
            }]
        );
    }

    #[test]
    fn join_adds_missing_prefix_and_keys() {
        let isupport = ISupport::default();
        assert_eq!(
            plan("/join rust,#secret ,key", &channel_ctx(&isupport)),
            [Action::Join(vec![
                ChannelJoin {
                    name: "#rust".into(),
                    key: None
                },
                ChannelJoin {
                    name: "#secret".into(),
                    key: Some("key".into())
                },
            ])]
        );
        assert!(matches!(
            plan("/join", &channel_ctx(&isupport))[..],
            [Action::Error(_)]
        ));
    }

    #[test]
    fn part_defaults_to_the_current_channel() {
        let isupport = ISupport::default();
        let ctx = channel_ctx(&isupport);
        assert_eq!(sent(&plan("/part", &ctx)), ["PART #rust"]);
        assert_eq!(
            sent(&plan("/part going home", &ctx)),
            ["PART #rust :going home"]
        );
        assert_eq!(sent(&plan("/part #other bye", &ctx)), ["PART #other bye"]);
        let query = Context {
            kind: BufferKind::Query,
            name: "bob",
            isupport: &isupport,
        };
        assert!(matches!(plan("/part", &query)[..], [Action::Error(_)]));
    }

    #[test]
    fn msg_query_and_notice() {
        let isupport = ISupport::default();
        let ctx = channel_ctx(&isupport);
        assert_eq!(
            plan("/msg bob hi there", &ctx),
            [Action::Say {
                target: "bob".into(),
                text: "hi there".into(),
                kind: SayKind::Message
            }]
        );
        assert_eq!(plan("/query bob", &ctx), [Action::OpenQuery("bob".into())]);
        assert_eq!(plan("/query bob hey", &ctx).len(), 2);
        assert!(matches!(
            plan("/notice bob psst", &ctx)[..],
            [Action::Say {
                kind: SayKind::Notice,
                ..
            }]
        ));
        assert!(matches!(plan("/msg bob", &ctx)[..], [Action::Error(_)]));
    }

    #[test]
    fn channel_commands_use_the_current_channel() {
        let isupport = ISupport::default();
        let ctx = channel_ctx(&isupport);
        assert_eq!(sent(&plan("/topic", &ctx)), ["TOPIC #rust"]);
        assert_eq!(
            sent(&plan("/topic Rust talk", &ctx)),
            ["TOPIC #rust :Rust talk"]
        );
        assert_eq!(
            sent(&plan("/kick bob be nice", &ctx)),
            ["KICK #rust bob :be nice"]
        );
        assert_eq!(sent(&plan("/kick #other bob", &ctx)), ["KICK #other bob"]);
        assert_eq!(sent(&plan("/mode +o bob", &ctx)), ["MODE #rust +o bob"]);
        assert_eq!(sent(&plan("/mode alice +i", &ctx)), ["MODE alice +i"]);
        assert_eq!(sent(&plan("/invite bob", &ctx)), ["INVITE bob #rust"]);
        assert_eq!(sent(&plan("/names", &ctx)), ["NAMES #rust"]);
    }

    #[test]
    fn misc_commands() {
        let isupport = ISupport::default();
        let ctx = channel_ctx(&isupport);
        assert_eq!(sent(&plan("/nick alice2", &ctx)), ["NICK alice2"]);
        assert_eq!(sent(&plan("/away lunch", &ctx)), ["AWAY lunch"]);
        assert_eq!(sent(&plan("/back", &ctx)), ["AWAY"]);
        assert_eq!(sent(&plan("/whois bob", &ctx)), ["WHOIS bob"]);
        assert_eq!(
            sent(&plan("/ctcp bob version", &ctx)),
            ["PRIVMSG bob \u{1}VERSION\u{1}"]
        );
        assert_eq!(
            sent(&plan("/quote PRIVMSG #a :raw text", &ctx)),
            ["PRIVMSG #a :raw text"]
        );
        assert_eq!(
            sent(&plan("/ns identify secret", &ctx)),
            ["NS identify secret"]
        );
        assert_eq!(sent(&plan("/MOTD", &ctx)), ["MOTD"]);
        assert_eq!(plan("/close", &ctx), [Action::Close]);
        assert_eq!(plan("/clear", &ctx), [Action::Clear]);
        assert_eq!(
            plan("/quit gone", &ctx),
            [Action::Disconnect(Some("gone".into()))]
        );
        assert_eq!(plan("/disconnect", &ctx), [Action::Disconnect(None)]);
        assert_eq!(plan("/help", &ctx).len(), COMMANDS.len() + 2);
    }

    #[test]
    fn cloud_commands() {
        let isupport = ISupport::default();
        let ctx = channel_ctx(&isupport);
        assert_eq!(plan("/summary", &ctx), [Action::Summarize(None)]);
        assert_eq!(plan("/catchup 80", &ctx), [Action::Summarize(Some(80))]);
        assert_eq!(plan("/summary 9999", &ctx), [Action::Summarize(Some(500))]);
        assert!(matches!(
            plan("/summary lots", &ctx)[..],
            [Action::Error(_)]
        ));
        assert_eq!(
            plan("/translate", &ctx),
            [Action::Translate {
                language: None,
                text: None
            }]
        );
        assert_eq!(
            plan("/tr German good morning all", &ctx),
            [Action::Translate {
                language: Some("German".into()),
                text: Some("good morning all".into())
            }]
        );
        assert_eq!(
            plan("/translate Croatian", &ctx),
            [Action::Translate {
                language: Some("Croatian".into()),
                text: None
            }]
        );
        assert_eq!(
            plan("/ai what is going on?", &ctx),
            [Action::Ask("what is going on?".into())]
        );
        assert!(matches!(plan("/ai", &ctx)[..], [Action::Error(_)]));
    }

    #[test]
    fn whois_in_a_query_defaults_to_the_other_user() {
        let isupport = ISupport::default();
        let ctx = Context {
            kind: BufferKind::Query,
            name: "bob",
            isupport: &isupport,
        };
        assert_eq!(sent(&plan("/whois", &ctx)), ["WHOIS bob"]);
    }

    #[test]
    fn splits_long_text_at_spaces() {
        let text = "word ".repeat(30);
        let parts = split_text(text.trim(), 40);
        assert!(parts.iter().all(|part| part.len() <= 40));
        assert_eq!(parts.join(" "), text.trim());
    }

    #[test]
    fn splits_without_breaking_characters() {
        let text = "ž".repeat(30);
        let parts = split_text(&text, 17);
        assert!(parts.iter().all(|part| part.len() <= 17));
        assert_eq!(parts.concat(), text);
    }

    #[test]
    fn every_line_break_starts_a_message() {
        assert_eq!(
            split_text("one\r\ntwo\n\nthree", 100),
            ["one", "two", "three"]
        );
    }

    #[test]
    fn reserves_room_for_the_message_header() {
        let max = max_text_bytes("alice", Some("ali@example.org"), "#rust", SayKind::Message);
        let line = format!(
            ":alice!ali@example.org PRIVMSG #rust :{}\r\n",
            "x".repeat(max)
        );
        assert_eq!(line.len(), 512);
        let action = max_text_bytes("alice", Some("ali@example.org"), "#rust", SayKind::Action);
        assert_eq!(action, max - 9);
        assert!(max_text_bytes("alice", None, "#rust", SayKind::Message) < max);
    }

    #[test]
    fn finds_and_replaces_words() {
        assert_eq!(word_start("hello wor", 9), 6);
        assert_eq!(word_start("ali", 3), 0);
        assert_eq!(word_start("čao ža", 6), 4);
        assert_eq!(
            replace_range("hi al there", 3, 5, "alice "),
            ("hi alice  there".into(), 9)
        );
    }

    #[test]
    fn completes_nicks_channels_and_commands() {
        let isupport = ISupport::default();
        let nicks = ["bob", "Alice", "alfred"];
        assert_eq!(
            completions("al", true, &nicks, &[], &isupport),
            ["Alice: ", "alfred: "]
        );
        assert_eq!(
            completions("AL", false, &nicks, &[], &isupport),
            ["Alice ", "alfred "]
        );
        assert_eq!(
            completions("#ru", false, &nicks, &["#rust", "#ruby", "#go"], &isupport),
            ["#rust ", "#ruby "]
        );
        assert_eq!(completions("/jo", true, &nicks, &[], &isupport), ["/join "]);
        assert!(completions("", true, &nicks, &[], &isupport).is_empty());
    }
}
