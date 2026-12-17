//! Access control: per-device tokens for the app, and a password for the
//! owner dashboard. Tokens are stored only as SHA-256 hashes.

use sha2::{Digest, Sha256};

const TOKEN_PREFIX: &str = "cat_";
/// Access keys for members of private networks.
const ACCESS_KEY_PREFIX: &str = "cak_";

pub fn sha256_hex(text: &str) -> String {
    hex(Sha256::digest(text.as_bytes()))
}

pub fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A new device token from 32 random bytes.
pub fn new_token(random: &[u8; 32]) -> String {
    format!("{TOKEN_PREFIX}{}", base64url(random))
}

/// A new access key for a member account, from 32 random bytes. The prefix
/// makes leaked keys easy to recognize.
pub fn new_access_key(random: &[u8; 32]) -> String {
    format!("{ACCESS_KEY_PREFIX}{}", base64url(random))
}

/// The token in an `Authorization: Bearer …` header, if it looks like one of ours.
pub fn bearer(header: Option<&str>) -> Option<&str> {
    let token = header?.strip_prefix("Bearer ")?.trim();
    (token.starts_with(TOKEN_PREFIX) && token.len() <= 128).then_some(token)
}

/// The user name and password in an `Authorization: Basic …` header.
pub fn basic_credentials(header: Option<&str>) -> Option<(String, String)> {
    let encoded = header?.strip_prefix("Basic ")?.trim();
    let decoded = String::from_utf8(base64_decode(encoded)?).ok()?;
    let (user, password) = decoded.split_once(':')?;
    Some((user.to_string(), password.to_string()))
}

/// The password in an `Authorization: Basic …` header.
pub fn basic_password(header: Option<&str>) -> Option<String> {
    basic_credentials(header).map(|(_user, password)| password)
}

/// Whether a user name and password are the ones in `expected`, written
/// `user:password`. Both parts are compared, as digests, in constant time.
pub fn login_matches(user: &str, password: &str, expected: &str) -> bool {
    let Some((expected_user, expected_password)) = expected.split_once(':') else {
        return false;
    };
    let user_ok = !expected_user.is_empty()
        && constant_time_eq(
            &Sha256::digest(user.as_bytes()),
            &Sha256::digest(expected_user.as_bytes()),
        );
    password_matches(password, expected_password) && user_ok
}

/// Compares secrets without revealing, through timing, where they differ.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Whether `given` is the admin password, comparing digests in constant time.
pub fn password_matches(given: &str, expected: &str) -> bool {
    !expected.is_empty()
        && constant_time_eq(
            &Sha256::digest(given.as_bytes()),
            &Sha256::digest(expected.as_bytes()),
        )
}

fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        let symbols = chunk.len() + 1;
        for i in 0..symbols {
            out.push(char::from(TABLE[(n >> (18 - 6 * i)) as usize & 63]));
        }
    }
    out
}

/// Decodes standard or URL-safe base64, with or without padding.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let symbols: Vec<u8> = text.bytes().filter(|c| *c != b'=').collect();
    let mut out = Vec::with_capacity(symbols.len() * 3 / 4);
    for chunk in symbols.chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= value(*c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_and_reads_tokens() {
        let token = new_token(&[7u8; 32]);
        assert!(token.starts_with("cat_"));
        assert_eq!(token.len(), 4 + 43);
        let header = format!("Bearer {token}");
        assert_eq!(bearer(Some(&header)), Some(token.as_str()));
        assert_eq!(bearer(Some("Bearer other")), None);
        assert_eq!(bearer(Some("Basic abc")), None);
        assert_eq!(bearer(None), None);
        let key = new_access_key(&[9u8; 32]);
        assert!(key.starts_with("cak_") && key.len() == 47);
        assert!(!key.contains([':', ' ']), "keys work as PASS account:key");
    }

    #[test]
    fn hashes_tokens() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn reads_basic_auth() {
        // "admin:open sesame"
        assert_eq!(
            basic_password(Some("Basic YWRtaW46b3BlbiBzZXNhbWU=")).as_deref(),
            Some("open sesame")
        );
        assert_eq!(basic_password(Some("Basic !!!")), None);
        assert_eq!(basic_password(Some("Bearer x")), None);
        // "bob:pass:word!" — passwords may contain colons.
        assert_eq!(
            basic_credentials(Some("Basic Ym9iOnBhc3M6d29yZCE=")),
            Some(("bob".to_string(), "pass:word!".to_string()))
        );
    }

    #[test]
    fn checks_user_and_password_together() {
        assert!(login_matches("bob", "pass:word!", "bob:pass:word!"));
        assert!(!login_matches("Bob", "pass:word!", "bob:pass:word!"));
        assert!(!login_matches("alice", "pass:word!", "bob:pass:word!"));
        assert!(!login_matches("bob", "pass", "bob:pass:word!"));
        assert!(!login_matches("bob", "", "bob:"));
        assert!(!login_matches("", "secret", ":secret"));
        assert!(!login_matches("bob", "secret", "no colon"));
    }

    #[test]
    fn compares_in_constant_time() {
        assert!(constant_time_eq(b"same", b"same"));
        assert!(!constant_time_eq(b"same", b"sane"));
        assert!(!constant_time_eq(b"short", b"longer"));
        assert!(password_matches("pw", "pw"));
        assert!(!password_matches("pw", "other"));
        assert!(!password_matches("", ""));
    }

    #[test]
    fn base64_round_trips() {
        for len in 0..20 {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(base64_decode(&base64url(&bytes)).unwrap(), bytes);
        }
    }
}
