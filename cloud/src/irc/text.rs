//! Name rules, masks, cloaks and timestamps for the network server.

use irc_proto::CaseMapping;
use sha2::{Digest, Sha256};

/// How the server compares names. ASCII is the simplest rule clients agree on.
pub const CASEMAPPING: CaseMapping = CaseMapping::Ascii;
pub const NICKLEN: usize = 30;
pub const CHANNELLEN: usize = 50;
pub const USERLEN: usize = 10;
pub const REALNAMELEN: usize = 100;
pub const TOPICLEN: usize = 390;
pub const AWAYLEN: usize = 200;
pub const KICKLEN: usize = 255;
pub const KEYLEN: usize = 23;

/// The canonical form of a nickname or channel name, for lookups.
pub fn fold(name: &str) -> String {
    CASEMAPPING.fold(name)
}

/// Nicknames start with a letter or one of `[]\`_^{|}` and continue with
/// letters, digits, those characters and `-`.
pub fn valid_nick(nick: &str) -> bool {
    let special = |c: char| "[]\\`_^{|}".contains(c);
    let mut chars = nick.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    nick.len() <= NICKLEN
        && (first.is_ascii_alphabetic() || special(first))
        && chars.all(|c| c.is_ascii_alphanumeric() || special(c) || c == '-')
}

/// Channel names are `#` and at least one more character, without spaces,
/// commas, colons or control characters.
pub fn valid_channel(name: &str) -> bool {
    name.len() > 1
        && name.len() <= CHANNELLEN
        && name.starts_with('#')
        && !name
            .chars()
            .any(|c| c == ' ' || c == ',' || c == ':' || c.is_control())
}

/// A channel key: no spaces, commas or control characters.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= KEYLEN
        && !key.chars().any(|c| c == ' ' || c == ',' || c.is_control())
}

/// The username shown in hostmasks. Without ident lookups it carries the
/// conventional `~` mark.
pub fn sanitize_user(user: &str) -> String {
    let clean: String = user
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(USERLEN - 1)
        .collect();
    if clean.is_empty() {
        "~user".to_string()
    } else {
        format!("~{clean}")
    }
}

/// The longest prefix of `text` that fits in `max` bytes, cut at a character boundary.
pub fn truncate(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Glob matching with `*` and `?`, ignoring case under the server's casemapping.
pub fn mask_matches(mask: &str, text: &str) -> bool {
    let mask: Vec<char> = fold(mask).chars().collect();
    let text: Vec<char> = fold(text).chars().collect();
    let (mut m, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if m < mask.len() && (mask[m] == '?' || mask[m] == text[t]) {
            m += 1;
            t += 1;
        } else if m < mask.len() && mask[m] == '*' {
            star = Some((m, t));
            m += 1;
        } else if let Some((star_m, star_t)) = star {
            m = star_m + 1;
            t = star_t + 1;
            star = Some((star_m, star_t + 1));
        } else {
            return false;
        }
    }
    mask[m..].iter().all(|c| *c == '*')
}

/// Completes a ban mask: `nick` becomes `nick!*@*`, `user@host` becomes
/// `*!user@host`, and `nick!user` becomes `nick!user@*`.
pub fn normalize_mask(mask: &str) -> String {
    let (front, host) = match mask.split_once('@') {
        Some((front, host)) => (front, if host.is_empty() { "*" } else { host }),
        None => (mask, "*"),
    };
    let (nick, user) = match front.split_once('!') {
        Some((nick, user)) => (nick, user),
        None if mask.contains('@') => ("*", front),
        None => (front, "*"),
    };
    let nick = if nick.is_empty() { "*" } else { nick };
    let user = if user.is_empty() { "*" } else { user };
    format!("{nick}!{user}@{host}")
}

/// A stable pseudonym for an address, so hostmasks never reveal where
/// people connect from. Keyed, so it can't be reversed by trying every
/// address. It ends in `.<suffix>`, the network's own.
pub fn cloak(key: &str, address: &str, suffix: &str) -> String {
    let mac = hmac_sha256(key.as_bytes(), address.as_bytes());
    let mut out = String::with_capacity(16);
    for byte in &mac[..5] {
        out.push_str(&format!("{byte:02x}"));
    }
    format!("{out}.{suffix}")
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |byte: u8| block.map(|b| b ^ byte);
    let inner = Sha256::new()
        .chain_update(pad(0x36))
        .chain_update(message)
        .finalize();
    Sha256::new()
        .chain_update(pad(0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}

/// Milliseconds since 1970 as `YYYY-MM-DDThh:mm:ss.sssZ`, the server-time format.
pub fn iso_time(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let rest = seconds.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Reads a server-time timestamp back into milliseconds since 1970.
/// Fractional seconds and the `Z` are optional.
pub fn parse_iso_time(text: &str) -> Option<i64> {
    let text = text.strip_suffix('Z').unwrap_or(text);
    let (date, time) = text.split_once('T')?;
    let mut date_parts = date.splitn(3, '-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    let (clock, fraction) = time.split_once('.').unwrap_or((time, ""));
    let mut clock_parts = clock.splitn(3, ':');
    let hour: i64 = clock_parts.next()?.parse().ok()?;
    let minute: i64 = clock_parts.next()?.parse().ok()?;
    let second: i64 = clock_parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let millis = match fraction {
        "" => 0,
        digits if digits.chars().all(|c| c.is_ascii_digit()) => {
            let padded = format!("{:0<3}", &digits[..digits.len().min(3)]);
            padded.parse::<i64>().ok()?
        }
        _ => return None,
    };
    let days = days_from_civil(year, month, day);
    Some(((days * 86_400 + hour * 3600 + minute * 60 + second) * 1000) + millis)
}

/// Days since 1970-01-01 from a civil date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_nicknames() {
        assert!(valid_nick("alice"));
        assert!(valid_nick("[bob]_2"));
        assert!(valid_nick("a-b"));
        assert!(!valid_nick(""));
        assert!(!valid_nick("1alice"));
        assert!(!valid_nick("-alice"));
        assert!(!valid_nick("al ice"));
        assert!(!valid_nick("željko"));
        assert!(!valid_nick(&"a".repeat(NICKLEN + 1)));
    }

    #[test]
    fn checks_channel_names() {
        assert!(valid_channel("#rust"));
        assert!(valid_channel("#čaj"));
        assert!(!valid_channel("#"));
        assert!(!valid_channel("rust"));
        assert!(!valid_channel("#a,b"));
        assert!(!valid_channel("#a b"));
        assert!(!valid_channel("#a:b"));
        assert!(!valid_channel("#a\u{7}"));
        assert!(!valid_channel(&format!("#{}", "a".repeat(CHANNELLEN))));
    }

    #[test]
    fn folds_ascii_only() {
        assert_eq!(fold("#Rust[1]"), "#rust[1]");
        assert_eq!(fold("Nick"), fold("NICK"));
    }

    #[test]
    fn cleans_usernames() {
        assert_eq!(sanitize_user("alice"), "~alice");
        assert_eq!(sanitize_user("a l!ce"), "~alce");
        assert_eq!(sanitize_user("verylongusername"), "~verylongu");
        assert_eq!(sanitize_user("!!!"), "~user");
    }

    #[test]
    fn truncates_at_character_boundaries() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello", 3), "hel");
        assert_eq!(truncate("čaj", 1), "");
        assert_eq!(truncate("čaj", 2), "č");
    }

    #[test]
    fn matches_masks() {
        assert!(mask_matches("*!*@*", "nick!~u@host"));
        assert!(mask_matches("Nick!*@*", "nick!~u@host"));
        assert!(mask_matches("n?ck*", "nick!~u@host"));
        assert!(mask_matches("*@abc.chatapp", "x!~y@abc.chatapp"));
        assert!(!mask_matches("*@abc.chatapp", "x!~y@abd.chatapp"));
        assert!(mask_matches("a*b*c", "aXXbYYc"));
        assert!(!mask_matches("a*b*c", "aXXbYY"));
        assert!(mask_matches("**", ""));
    }

    #[test]
    fn completes_masks() {
        assert_eq!(normalize_mask("nick"), "nick!*@*");
        assert_eq!(normalize_mask("user@host"), "*!user@host");
        assert_eq!(normalize_mask("nick!user"), "nick!user@*");
        assert_eq!(normalize_mask("*!*@host"), "*!*@host");
        assert_eq!(normalize_mask("@host"), "*!*@host");
    }

    #[test]
    fn cloaks_are_stable_and_keyed() {
        let one = cloak("key", "198.51.100.7", "chatapp");
        assert_eq!(one, cloak("key", "198.51.100.7", "chatapp"));
        assert_ne!(one, cloak("other key", "198.51.100.7", "chatapp"));
        assert_ne!(one, cloak("key", "198.51.100.8", "chatapp"));
        assert!(one.ends_with(".chatapp"));
        assert_eq!(one.len(), "0123456789.chatapp".len());
        assert!(cloak("key", "198.51.100.7", "team").ends_with(".team"));
    }

    #[test]
    fn hmac_matches_the_standard_test_vector() {
        // RFC 4231, test case 2.
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn writes_and_reads_server_time() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_time(1_797_475_197_123), "2026-12-17T02:39:57.123Z");
        assert_eq!(
            parse_iso_time("2026-12-17T02:39:57.123Z"),
            Some(1_797_475_197_123)
        );
        assert_eq!(
            parse_iso_time("2026-12-17T02:39:57Z"),
            Some(1_797_475_197_000)
        );
        assert_eq!(
            parse_iso_time("2026-12-17T02:39:57.1Z"),
            Some(1_797_475_197_100)
        );
        assert_eq!(
            parse_iso_time("2024-02-29T00:00:00.000Z"),
            Some(1_709_164_800_000)
        );
        assert_eq!(parse_iso_time("yesterday"), None);
        assert_eq!(parse_iso_time("2026-13-01T00:00:00Z"), None);
        for ms in [0, 951_782_400_000, 1_797_475_197_999, 4_102_444_800_000] {
            assert_eq!(parse_iso_time(&iso_time(ms)), Some(ms));
        }
    }
}
