//! Server features announced in RPL_ISUPPORT (numeric 005).

use super::casemap::CaseMapping;

/// What the server told us about its rules: channel prefixes, membership
/// ranks, mode types and so on. Unknown features keep the protocol defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ISupport {
    pub network: Option<String>,
    pub casemapping: CaseMapping,
    /// Characters that start a channel name.
    pub chantypes: String,
    /// Membership modes and their prefix symbols, highest rank first.
    pub prefixes: Vec<(char, char)>,
    /// The CHANMODES groups: list modes, modes that always take a parameter,
    /// modes that take one only when set, and flags.
    pub chanmodes: [String; 4],
    /// Prefixes that address a message to part of a channel, like `@#chan`.
    pub statusmsg: String,
    pub nicklen: Option<usize>,
}

impl Default for ISupport {
    fn default() -> Self {
        Self {
            network: None,
            casemapping: CaseMapping::Rfc1459,
            chantypes: "#&".to_string(),
            prefixes: vec![('o', '@'), ('v', '+')],
            chanmodes: [
                "b".to_string(),
                "k".to_string(),
                "l".to_string(),
                "imnpst".to_string(),
            ],
            statusmsg: String::new(),
            nicklen: None,
        }
    }
}

/// One change in a MODE command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeChange<'a> {
    pub adding: bool,
    pub mode: char,
    pub param: Option<&'a str>,
}

impl ISupport {
    /// Applies the feature tokens of one RPL_ISUPPORT reply.
    pub fn apply_tokens<'a>(&mut self, tokens: impl IntoIterator<Item = &'a str>) {
        for token in tokens {
            self.apply_token(token);
        }
    }

    fn apply_token(&mut self, token: &str) {
        if let Some(key) = token.strip_prefix('-') {
            let defaults = Self::default();
            match key {
                "NETWORK" => self.network = None,
                "CASEMAPPING" => self.casemapping = defaults.casemapping,
                "CHANTYPES" => self.chantypes = defaults.chantypes,
                "PREFIX" => self.prefixes = defaults.prefixes,
                "CHANMODES" => self.chanmodes = defaults.chanmodes,
                "STATUSMSG" => self.statusmsg.clear(),
                "NICKLEN" => self.nicklen = None,
                _ => {}
            }
            return;
        }
        let (key, value) = token.split_once('=').unwrap_or((token, ""));
        let value = unescape(value);
        match key {
            "NETWORK" if !value.is_empty() => self.network = Some(value),
            "CASEMAPPING" => self.casemapping = CaseMapping::from_token(&value),
            "CHANTYPES" => self.chantypes = value,
            "PREFIX" => {
                if let Some(prefixes) = parse_prefix(&value) {
                    self.prefixes = prefixes;
                }
            }
            "CHANMODES" => {
                let mut groups = value.split(',');
                for slot in &mut self.chanmodes {
                    *slot = groups.next().unwrap_or("").to_string();
                }
            }
            "STATUSMSG" => self.statusmsg = value,
            "NICKLEN" => self.nicklen = value.parse().ok(),
            _ => {}
        }
    }

    /// Whether `target` names a channel rather than a user.
    pub fn is_channel(&self, target: &str) -> bool {
        target
            .chars()
            .next()
            .is_some_and(|c| self.chantypes.contains(c))
    }

    /// The prefix symbol of a membership mode, such as `@` for `o`.
    pub fn symbol_for_mode(&self, mode: char) -> Option<char> {
        self.prefixes
            .iter()
            .find(|(m, _)| *m == mode)
            .map(|(_, symbol)| *symbol)
    }

    /// Rank of a prefix symbol; 0 is the highest.
    pub fn rank(&self, symbol: char) -> Option<usize> {
        self.prefixes.iter().position(|(_, s)| *s == symbol)
    }

    /// Splits leading membership prefixes off a NAMES entry: `@+nick` becomes
    /// `("@+", "nick")`.
    pub fn split_prefixes<'a>(&self, entry: &'a str) -> (&'a str, &'a str) {
        let end = entry
            .char_indices()
            .find(|(_, c)| self.rank(*c).is_none())
            .map_or(entry.len(), |(index, _)| index);
        entry.split_at(end)
    }

    /// The prefix symbols in `symbols`, highest rank first, without duplicates.
    pub fn sort_prefixes(&self, symbols: &str) -> String {
        self.prefixes
            .iter()
            .map(|(_, symbol)| *symbol)
            .filter(|symbol| symbols.contains(*symbol))
            .collect()
    }

    /// Whether a channel mode takes a parameter when it is set or unset.
    pub fn mode_takes_param(&self, mode: char, adding: bool) -> bool {
        if self.symbol_for_mode(mode).is_some()
            || self.chanmodes[0].contains(mode)
            || self.chanmodes[1].contains(mode)
        {
            return true;
        }
        adding && self.chanmodes[2].contains(mode)
    }

    /// Splits a channel MODE command into single changes, pairing each mode
    /// with its parameter.
    pub fn parse_mode_changes<'a>(&self, modes: &str, params: &'a [String]) -> Vec<ModeChange<'a>> {
        let mut adding = true;
        let mut params = params.iter();
        let mut changes = Vec::new();
        for c in modes.chars() {
            match c {
                '+' => adding = true,
                '-' => adding = false,
                mode => {
                    let param = if self.mode_takes_param(mode, adding) {
                        params.next().map(String::as_str)
                    } else {
                        None
                    };
                    changes.push(ModeChange {
                        adding,
                        mode,
                        param,
                    });
                }
            }
        }
        changes
    }
}

fn parse_prefix(value: &str) -> Option<Vec<(char, char)>> {
    if value.is_empty() {
        return Some(Vec::new());
    }
    let (modes, symbols) = value.strip_prefix('(')?.split_once(')')?;
    if modes.chars().count() != symbols.chars().count() {
        return None;
    }
    Some(modes.chars().zip(symbols.chars()).collect())
}

/// Decodes the `\xHH` escapes allowed in feature values.
fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\'
            && bytes.get(index + 1) == Some(&b'x')
            && let Some(byte) = value
                .get(index + 2..index + 4)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            index += 4;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn libera() -> ISupport {
        let mut isupport = ISupport::default();
        isupport.apply_tokens([
            "NETWORK=Libera.Chat",
            "CASEMAPPING=rfc1459",
            "CHANTYPES=#",
            "PREFIX=(qaohv)~&@%+",
            "CHANMODES=eIbq,k,flj,CFLMPQScgimnprstuz",
            "STATUSMSG=@+",
            "NICKLEN=16",
        ]);
        isupport
    }

    #[test]
    fn reads_common_features() {
        let isupport = libera();
        assert_eq!(isupport.network.as_deref(), Some("Libera.Chat"));
        assert_eq!(isupport.chantypes, "#");
        assert_eq!(isupport.prefixes.len(), 5);
        assert_eq!(isupport.symbol_for_mode('h'), Some('%'));
        assert_eq!(isupport.rank('~'), Some(0));
        assert_eq!(isupport.rank('+'), Some(4));
        assert_eq!(isupport.statusmsg, "@+");
        assert_eq!(isupport.nicklen, Some(16));
        assert!(isupport.is_channel("#rust"));
        assert!(!isupport.is_channel("&local"));
        assert!(!isupport.is_channel("alice"));
    }

    #[test]
    fn negated_features_return_to_defaults() {
        let mut isupport = libera();
        isupport.apply_tokens(["-NETWORK", "-PREFIX", "-CHANTYPES"]);
        assert_eq!(isupport.network, None);
        assert_eq!(isupport.prefixes, vec![('o', '@'), ('v', '+')]);
        assert_eq!(isupport.chantypes, "#&");
    }

    #[test]
    fn decodes_escaped_values() {
        let mut isupport = ISupport::default();
        isupport.apply_tokens(["NETWORK=Example\\x20Net"]);
        assert_eq!(isupport.network.as_deref(), Some("Example Net"));
    }

    #[test]
    fn ignores_malformed_prefix() {
        let mut isupport = ISupport::default();
        isupport.apply_tokens(["PREFIX=(ov)@"]);
        assert_eq!(isupport.prefixes, vec![('o', '@'), ('v', '+')]);
    }

    #[test]
    fn splits_and_sorts_prefixes() {
        let isupport = libera();
        assert_eq!(isupport.split_prefixes("@+alice"), ("@+", "alice"));
        assert_eq!(isupport.split_prefixes("bob"), ("", "bob"));
        assert_eq!(isupport.sort_prefixes("+@~"), "~@+");
    }

    #[test]
    fn pairs_modes_with_parameters() {
        let isupport = libera();
        let params: Vec<String> = ["alice", "bob", "secret", "*!*@spam", "10"]
            .map(String::from)
            .to_vec();
        let changes = isupport.parse_mode_changes("+ov-k+bl-n", &params);
        assert_eq!(
            changes,
            vec![
                ModeChange {
                    adding: true,
                    mode: 'o',
                    param: Some("alice")
                },
                ModeChange {
                    adding: true,
                    mode: 'v',
                    param: Some("bob")
                },
                ModeChange {
                    adding: false,
                    mode: 'k',
                    param: Some("secret")
                },
                ModeChange {
                    adding: true,
                    mode: 'b',
                    param: Some("*!*@spam")
                },
                ModeChange {
                    adding: true,
                    mode: 'l',
                    param: Some("10")
                },
                ModeChange {
                    adding: false,
                    mode: 'n',
                    param: None
                },
            ]
        );
    }

    #[test]
    fn unset_limit_takes_no_parameter() {
        let isupport = libera();
        let params = ["alice".to_string()];
        let changes = isupport.parse_mode_changes("-l+o", &params);
        assert_eq!(changes[0].param, None);
        assert_eq!(changes[1].param, Some("alice"));
    }
}
