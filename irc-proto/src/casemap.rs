//! Case-insensitive comparison of nicknames and channel names, as the server
//! defines it in its CASEMAPPING feature.

/// The rules a server uses to compare names without regard to case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaseMapping {
    /// Only A-Z and a-z are equivalent.
    Ascii,
    /// ASCII letters, plus `[]\~` matching `{}|^`. The protocol default.
    #[default]
    Rfc1459,
    /// Like `Rfc1459`, but `~` and `^` are distinct.
    StrictRfc1459,
    /// Unicode lower-casing, for servers that use PRECIS profiles.
    Unicode,
}

impl CaseMapping {
    /// Interprets the value of the CASEMAPPING feature.
    pub fn from_token(token: &str) -> Self {
        match token.to_ascii_lowercase().as_str() {
            "ascii" => Self::Ascii,
            "strict-rfc1459" => Self::StrictRfc1459,
            "rfc7613" | "rfc8265" | "precis" => Self::Unicode,
            _ => Self::Rfc1459,
        }
    }

    /// The canonical lower-case form of `name`.
    pub fn fold(self, name: &str) -> String {
        match self {
            Self::Unicode => name.to_lowercase(),
            _ => name.chars().map(|c| self.fold_char(c)).collect(),
        }
    }

    /// Whether two names are the same under these rules.
    pub fn equals(self, a: &str, b: &str) -> bool {
        self.fold(a) == self.fold(b)
    }

    fn fold_char(self, c: char) -> char {
        match c {
            'A'..='Z' => c.to_ascii_lowercase(),
            '[' if self != Self::Ascii => '{',
            ']' if self != Self::Ascii => '}',
            '\\' if self != Self::Ascii => '|',
            '~' if self == Self::Rfc1459 => '^',
            _ => c,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc1459_folds_brackets_and_tilde() {
        let cm = CaseMapping::Rfc1459;
        assert_eq!(cm.fold("Nick[Away]\\~"), "nick{away}|^");
        assert!(cm.equals("FOO[1]", "foo{1}"));
    }

    #[test]
    fn strict_rfc1459_keeps_tilde() {
        assert_eq!(CaseMapping::StrictRfc1459.fold("A~[]"), "a~{}");
    }

    #[test]
    fn ascii_folds_letters_only() {
        assert_eq!(CaseMapping::Ascii.fold("Nick[Away]~"), "nick[away]~");
    }

    #[test]
    fn unicode_lowercases_everything() {
        assert!(CaseMapping::Unicode.equals("ŽELJKO", "željko"));
    }

    #[test]
    fn reads_feature_tokens() {
        assert_eq!(CaseMapping::from_token("ascii"), CaseMapping::Ascii);
        assert_eq!(
            CaseMapping::from_token("strict-rfc1459"),
            CaseMapping::StrictRfc1459
        );
        assert_eq!(CaseMapping::from_token("rfc8265"), CaseMapping::Unicode);
        assert_eq!(CaseMapping::from_token("RFC1459"), CaseMapping::Rfc1459);
        assert_eq!(CaseMapping::from_token("unknown"), CaseMapping::Rfc1459);
    }
}
