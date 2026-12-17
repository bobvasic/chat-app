//! IRC messages: parsing the wire format, IRCv3 tags included, and writing it back.

use std::borrow::Cow;
use std::fmt;

/// An IRCv3 message tag, such as `time=2026-01-01T12:00:00.000Z`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub key: String,
    pub value: Option<String>,
}

/// Where a message came from: a server name, or a user as `nick!user@host`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub nick: String,
    pub user: Option<String>,
    pub host: Option<String>,
}

impl Source {
    pub fn parse(raw: &str) -> Self {
        let (rest, host) = match raw.split_once('@') {
            Some((rest, host)) => (rest, Some(host.to_string())),
            None => (raw, None),
        };
        let (nick, user) = match rest.split_once('!') {
            Some((nick, user)) => (nick, Some(user.to_string())),
            None => (rest, None),
        };
        Self {
            nick: nick.to_string(),
            user,
            host,
        }
    }

    /// True for server names: they contain a dot and have no user or host part.
    pub fn is_server(&self) -> bool {
        self.user.is_none() && self.host.is_none() && self.nick.contains('.')
    }

    /// The `user@host` part, when the server sent both halves.
    pub fn userhost(&self) -> Option<String> {
        Some(format!(
            "{}@{}",
            self.user.as_deref()?,
            self.host.as_deref()?
        ))
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.nick)?;
        if let Some(user) = &self.user {
            write!(f, "!{user}")?;
        }
        if let Some(host) = &self.host {
            write!(f, "@{host}")?;
        }
        Ok(())
    }
}

/// Why a line could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The line was empty.
    Empty,
    /// The line had tags or a source but no command.
    MissingCommand,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "empty line",
            Self::MissingCommand => "missing command",
        })
    }
}

impl std::error::Error for ParseError {}

/// One IRC protocol message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub tags: Vec<Tag>,
    pub source: Option<Source>,
    /// The command in upper case, or a three-digit numeric reply.
    pub command: String,
    pub params: Vec<String>,
}

impl Message {
    /// A message without tags or source, the way a client sends it.
    pub fn new(command: &str, params: &[&str]) -> Self {
        Self {
            tags: Vec::new(),
            source: None,
            command: command.to_ascii_uppercase(),
            params: params.iter().map(|param| (*param).to_string()).collect(),
        }
    }

    pub fn privmsg(target: &str, text: &str) -> Self {
        Self::new("PRIVMSG", &[target, text])
    }

    pub fn notice(target: &str, text: &str) -> Self {
        Self::new("NOTICE", &[target, text])
    }

    /// Parses one line of the protocol. A trailing CR LF is ignored.
    pub fn parse(line: &str) -> Result<Self, ParseError> {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim_matches(' ').is_empty() {
            return Err(ParseError::Empty);
        }
        let mut rest = line.trim_start_matches(' ');

        let mut tags = Vec::new();
        if let Some(stripped) = rest.strip_prefix('@') {
            let (raw, after) = split_word(stripped);
            tags = raw
                .split(';')
                .filter(|tag| !tag.is_empty())
                .map(parse_tag)
                .collect();
            rest = after.trim_start_matches(' ');
        }

        let mut source = None;
        if let Some(stripped) = rest.strip_prefix(':') {
            let (raw, after) = split_word(stripped);
            source = Some(Source::parse(raw));
            rest = after.trim_start_matches(' ');
        }

        let (command, mut rest) = split_word(rest);
        if command.is_empty() {
            return Err(ParseError::MissingCommand);
        }

        let mut params = Vec::new();
        loop {
            rest = rest.trim_start_matches(' ');
            if rest.is_empty() {
                break;
            }
            if let Some(trailing) = rest.strip_prefix(':') {
                params.push(trailing.to_string());
                break;
            }
            let (param, after) = split_word(rest);
            params.push(param.to_string());
            rest = after;
        }

        Ok(Self {
            tags,
            source,
            command: command.to_ascii_uppercase(),
            params,
        })
    }

    /// The parameter at `index`, if present.
    pub fn param(&self, index: usize) -> Option<&str> {
        self.params.get(index).map(String::as_str)
    }

    /// The value of the tag named `key`, if present and not empty.
    pub fn tag(&self, key: &str) -> Option<&str> {
        self.tags
            .iter()
            .find(|tag| tag.key == key)
            .and_then(|tag| tag.value.as_deref())
    }

    /// The nickname (or server name) of the sender.
    pub fn source_nick(&self) -> Option<&str> {
        self.source.as_ref().map(|source| source.nick.as_str())
    }

    /// The line to send, without the trailing CR LF. Line breaks and NUL bytes
    /// inside parameters become spaces, so a parameter can never smuggle in a
    /// second command.
    pub fn to_wire(&self) -> String {
        self.write(false)
    }

    /// Like [`Message::to_wire`], but the last parameter is always written
    /// as a trailing one (`:text`), the way servers send free text such as
    /// message bodies and reasons.
    pub fn to_wire_trailing(&self) -> String {
        self.write(true)
    }

    fn write(&self, force_trailing: bool) -> String {
        let mut out = String::with_capacity(64);
        if !self.tags.is_empty() {
            out.push('@');
            for (index, tag) in self.tags.iter().enumerate() {
                if index > 0 {
                    out.push(';');
                }
                out.push_str(&tag.key);
                if let Some(value) = &tag.value {
                    out.push('=');
                    escape_tag_value(value, &mut out);
                }
            }
            out.push(' ');
        }
        if let Some(source) = &self.source {
            out.push(':');
            out.push_str(&source.to_string());
            out.push(' ');
        }
        out.push_str(&self.command);
        if let Some((last, middle)) = self.params.split_last() {
            for param in middle {
                out.push(' ');
                out.push_str(&clean(param));
            }
            out.push(' ');
            let last = clean(last);
            if force_trailing || last.is_empty() || last.contains(' ') || last.starts_with(':') {
                out.push(':');
            }
            out.push_str(&last);
        }
        out
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_wire())
    }
}

fn split_word(text: &str) -> (&str, &str) {
    text.split_once(' ').unwrap_or((text, ""))
}

fn parse_tag(raw: &str) -> Tag {
    let (key, value) = match raw.split_once('=') {
        Some((key, value)) => (key, Some(unescape_tag_value(value))),
        None => (raw, None),
    };
    Tag {
        key: key.to_string(),
        value: value.filter(|value| !value.is_empty()),
    }
}

fn unescape_tag_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(':') => out.push(';'),
            Some('s') => out.push(' '),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn escape_tag_value(value: &str, out: &mut String) {
    for c in value.chars() {
        match c {
            ';' => out.push_str("\\:"),
            ' ' => out.push_str("\\s"),
            '\\' => out.push_str("\\\\"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
}

fn clean(param: &str) -> Cow<'_, str> {
    if param.contains(['\r', '\n', '\0']) {
        Cow::Owned(param.replace(['\r', '\n', '\0'], " "))
    } else {
        Cow::Borrowed(param)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_command_with_trailing_parameter() {
        let msg = Message::parse("PING :irc.example.net\r\n").unwrap();
        assert_eq!(msg.command, "PING");
        assert_eq!(msg.params, ["irc.example.net"]);
        assert!(msg.source.is_none());
        assert!(msg.tags.is_empty());
    }

    #[test]
    fn parses_source_and_parameters() {
        let msg = Message::parse(":alice!ali@example.org PRIVMSG #rust :hello there").unwrap();
        let source = msg.source.as_ref().unwrap();
        assert_eq!(source.nick, "alice");
        assert_eq!(source.user.as_deref(), Some("ali"));
        assert_eq!(source.host.as_deref(), Some("example.org"));
        assert_eq!(source.userhost().as_deref(), Some("ali@example.org"));
        assert_eq!(msg.params, ["#rust", "hello there"]);
        assert_eq!(msg.source_nick(), Some("alice"));
    }

    #[test]
    fn parses_tags_with_escapes() {
        let msg = Message::parse(
            "@time=2026-01-02T03:04:05.678Z;msgid=a\\sb\\:c\\\\d;flag;empty= :n!u@h PRIVMSG #c :hi",
        )
        .unwrap();
        assert_eq!(msg.tag("time"), Some("2026-01-02T03:04:05.678Z"));
        assert_eq!(msg.tag("msgid"), Some("a b;c\\d"));
        assert_eq!(msg.tags[2].key, "flag");
        assert_eq!(msg.tags[2].value, None);
        assert_eq!(msg.tag("empty"), None);
    }

    #[test]
    fn drops_trailing_backslash_in_tag_value() {
        let msg = Message::parse("@a=xyz\\ PING").unwrap();
        assert_eq!(msg.tag("a"), Some("xyz"));
    }

    #[test]
    fn keeps_empty_trailing_parameter() {
        let msg = Message::parse(":server 001 nick :").unwrap();
        assert_eq!(msg.params, ["nick", ""]);
    }

    #[test]
    fn tolerates_repeated_spaces() {
        let msg = Message::parse(":server  NOTICE   *  :  spaced  text").unwrap();
        assert_eq!(msg.params, ["*", "  spaced  text"]);
    }

    #[test]
    fn uppercases_commands() {
        assert_eq!(Message::parse("privmsg #a b").unwrap().command, "PRIVMSG");
        assert_eq!(Message::new("join", &["#a"]).command, "JOIN");
    }

    #[test]
    fn rejects_empty_and_commandless_lines() {
        assert_eq!(Message::parse("\r\n"), Err(ParseError::Empty));
        assert_eq!(Message::parse("   "), Err(ParseError::Empty));
        assert_eq!(Message::parse("@a=b"), Err(ParseError::MissingCommand));
        assert_eq!(Message::parse(":source"), Err(ParseError::MissingCommand));
    }

    #[test]
    fn writes_trailing_colon_only_when_needed() {
        assert_eq!(Message::new("JOIN", &["#rust"]).to_wire(), "JOIN #rust");
        assert_eq!(
            Message::privmsg("#rust", "hello world").to_wire(),
            "PRIVMSG #rust :hello world"
        );
        assert_eq!(Message::privmsg("#a", ":)").to_wire(), "PRIVMSG #a ::)");
        assert_eq!(Message::new("AWAY", &[""]).to_wire(), "AWAY :");
        assert_eq!(Message::new("AWAY", &[]).to_wire(), "AWAY");
    }

    #[test]
    fn can_always_mark_the_last_parameter_as_trailing() {
        let msg = Message::new("AWAY", &["brb"]);
        assert_eq!(msg.to_wire(), "AWAY brb");
        assert_eq!(msg.to_wire_trailing(), "AWAY :brb");
        assert_eq!(Message::new("QUIT", &[]).to_wire_trailing(), "QUIT");
    }

    #[test]
    fn line_breaks_cannot_inject_commands() {
        let msg = Message::privmsg("#a", "hi\r\nQUIT :bye");
        assert_eq!(msg.to_wire(), "PRIVMSG #a :hi  QUIT :bye");
    }

    #[test]
    fn round_trips_through_the_wire_format() {
        let line = "@label=x\\sy :nick!user@host PRIVMSG #chan :text with : colon";
        let msg = Message::parse(line).unwrap();
        assert_eq!(msg.to_wire(), line);
        assert_eq!(Message::parse(&msg.to_wire()).unwrap(), msg);
    }

    #[test]
    fn recognises_server_sources() {
        assert!(Source::parse("irc.libera.chat").is_server());
        assert!(!Source::parse("alice").is_server());
        assert!(!Source::parse("a.b!c@d").is_server());
        assert_eq!(Source::parse("nick@host").host.as_deref(), Some("host"));
    }
}
