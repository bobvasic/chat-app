//! Client-to-client requests (CTCP) carried inside PRIVMSG and NOTICE text,
//! such as `\x01ACTION waves\x01`.

const DELIMITER: char = '\u{1}';

/// Splits a CTCP message into its upper-cased command and its argument text.
/// Returns `None` for ordinary text.
pub fn parse(text: &str) -> Option<(String, String)> {
    let inner = text.strip_prefix(DELIMITER)?;
    let inner = inner.strip_suffix(DELIMITER).unwrap_or(inner);
    let (command, args) = inner.split_once(' ').unwrap_or((inner, ""));
    if command.is_empty() {
        return None;
    }
    Some((command.to_ascii_uppercase(), args.to_string()))
}

/// Wraps a command and its arguments as CTCP text.
pub fn encode(command: &str, args: &str) -> String {
    if args.is_empty() {
        format!("{DELIMITER}{command}{DELIMITER}")
    } else {
        format!("{DELIMITER}{command} {args}{DELIMITER}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_action() {
        assert_eq!(
            parse("\u{1}ACTION waves hello\u{1}"),
            Some(("ACTION".to_string(), "waves hello".to_string()))
        );
    }

    #[test]
    fn tolerates_missing_final_delimiter_and_lower_case() {
        assert_eq!(
            parse("\u{1}version"),
            Some(("VERSION".to_string(), String::new()))
        );
    }

    #[test]
    fn ignores_plain_text() {
        assert_eq!(parse("hello"), None);
        assert_eq!(parse("\u{1}\u{1}"), None);
    }

    #[test]
    fn encodes_with_and_without_arguments() {
        assert_eq!(encode("VERSION", ""), "\u{1}VERSION\u{1}");
        assert_eq!(encode("PING", "123"), "\u{1}PING 123\u{1}");
    }
}
