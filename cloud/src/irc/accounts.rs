//! Member accounts, for networks where only members may connect.
//!
//! The owner gives each member an account name and an access key. Keys are
//! long random secrets, so only their SHA-256 digests are stored, and
//! digests are compared in constant time.

use sha2::{Digest, Sha256};

use super::text::fold;
use crate::auth::constant_time_eq;

/// Longest account name. Nicknames add a suffix, like `bob_laptop`.
pub const ACCOUNTLEN: usize = 20;

/// A member who logged in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// The account name, in lowercase.
    pub name: String,
    /// Network operators get operator status when they log in.
    pub oper: bool,
}

/// Where the runtime keeps member accounts.
pub trait Accounts {
    /// The account, if `key` is its access key. Names compare without case.
    fn verify(&self, name: &str, key: &str) -> Option<Account>;
    /// Notes a successful login.
    fn logged_in(&mut self, name: &str, now: i64);
}

/// A network without accounts: nobody can log in.
pub struct NoAccounts;

impl Accounts for NoAccounts {
    fn verify(&self, _name: &str, _key: &str) -> Option<Account> {
        None
    }

    fn logged_in(&mut self, _name: &str, _now: i64) {}
}

/// Successful logins a test can watch: account name and time.
#[cfg(test)]
pub type Logins = std::rc::Rc<std::cell::RefCell<Vec<(String, i64)>>>;

/// Accounts held in memory, for tests.
#[cfg(test)]
#[derive(Default)]
pub struct MemoryAccounts {
    /// Name, key digest and operator status.
    pub accounts: Vec<(String, String, bool)>,
    pub logins: Logins,
}

#[cfg(test)]
impl MemoryAccounts {
    pub fn add(&mut self, name: &str, key: &str, oper: bool) {
        self.accounts
            .push((name.to_string(), key_digest(key), oper));
    }
}

#[cfg(test)]
impl Accounts for MemoryAccounts {
    fn verify(&self, name: &str, key: &str) -> Option<Account> {
        let name = fold(name);
        let (found, digest, oper) = self.accounts.iter().find(|(n, _, _)| *n == name)?;
        key_matches(key, digest).then(|| Account {
            name: found.clone(),
            oper: *oper,
        })
    }

    fn logged_in(&mut self, name: &str, now: i64) {
        self.logins.borrow_mut().push((name.to_string(), now));
    }
}

/// Account names start with a letter and continue with lowercase letters,
/// digits and hyphens, so every account name is also a valid nickname.
pub fn valid_account_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= ACCOUNTLEN
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The digest stored for an access key.
pub fn key_digest(key: &str) -> String {
    crate::auth::hex(Sha256::digest(key.as_bytes()))
}

/// Whether `key` is the access key behind `digest`. The work is the same
/// whether or not it matches.
pub fn key_matches(key: &str, digest: &str) -> bool {
    !key.is_empty() && constant_time_eq(key_digest(key).as_bytes(), digest.as_bytes())
}

/// Whether an account may use a nickname: the account name itself, or the
/// name followed by `_` or `|` and more, like `bob_laptop` or `bob|away`.
/// Account names can't contain those characters, so no two accounts can
/// claim the same nickname.
pub fn owns_nick(account: &str, nick: &str) -> bool {
    let nick = fold(nick);
    match nick.strip_prefix(account) {
        Some("") => true,
        Some(rest) => rest.starts_with('_') || rest.starts_with('|'),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_account_names() {
        assert!(valid_account_name("bob"));
        assert!(valid_account_name("jelena-s"));
        assert!(valid_account_name("a1"));
        assert!(!valid_account_name(""));
        assert!(!valid_account_name("Bob"));
        assert!(!valid_account_name("1bob"));
        assert!(!valid_account_name("bob_2"));
        assert!(!valid_account_name("bob|x"));
        assert!(!valid_account_name("bob smith"));
        assert!(!valid_account_name(&"a".repeat(ACCOUNTLEN + 1)));
        assert!(valid_account_name(&"a".repeat(ACCOUNTLEN)));
    }

    #[test]
    fn matches_keys_by_digest() {
        let digest = key_digest("cak_secret");
        assert_eq!(digest.len(), 64);
        assert!(key_matches("cak_secret", &digest));
        assert!(!key_matches("cak_secreT", &digest));
        assert!(!key_matches("", &key_digest("")));
    }

    #[test]
    fn nicknames_belong_to_their_account() {
        assert!(owns_nick("bob", "bob"));
        assert!(owns_nick("bob", "Bob"));
        assert!(owns_nick("bob", "bob_laptop"));
        assert!(owns_nick("bob", "bob|away"));
        assert!(owns_nick("bob", "bob_"));
        assert!(!owns_nick("bob", "bobby"));
        assert!(!owns_nick("bob", "bob-x"));
        assert!(!owns_nick("bob", "bo"));
        assert!(!owns_nick("bob", "alice"));
        assert!(!owns_nick("bob", "_bob"));
    }

    #[test]
    fn verifies_members_in_memory() {
        let mut accounts = MemoryAccounts::default();
        accounts.add("bob", "key-1", true);
        assert_eq!(
            accounts.verify("BOB", "key-1"),
            Some(Account {
                name: "bob".into(),
                oper: true
            })
        );
        assert_eq!(accounts.verify("bob", "key-2"), None);
        assert_eq!(accounts.verify("alice", "key-1"), None);
        assert_eq!(NoAccounts.verify("bob", "key-1"), None);
    }
}
