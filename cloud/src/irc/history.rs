//! Channel history for the chathistory extension: what is stored, how a
//! request selects messages, and an in-memory store for tests.

use super::text::parse_iso_time;

/// One stored message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Position in the store; later messages have larger ids.
    pub id: i64,
    /// The folded channel name.
    pub target: String,
    pub msgid: String,
    /// Milliseconds since 1970.
    pub time: i64,
    /// `nick!user@host` of the sender.
    pub source: String,
    /// `PRIVMSG` or `NOTICE`.
    pub command: String,
    /// The channel name as the sender wrote it.
    pub display_target: String,
    pub text: String,
    /// Client-only tags (`+name=value;…`), escaped as on the wire, or empty.
    pub tags: String,
}

/// Where stored history lives. Ids are positions: the store hands them out
/// in increasing order.
pub trait History {
    /// Stores `entry` and returns its id.
    fn append(&mut self, entry: Entry) -> i64;
    /// The id of the message with this msgid, in this target.
    fn id_of(&self, target: &str, msgid: &str) -> Option<i64>;
    /// The id of the last message at or before `time`, or 0.
    fn last_id_until(&self, target: &str, time: i64) -> i64;
    /// The id of the first message at or after `time`, or `i64::MAX`.
    fn first_id_from(&self, target: &str, time: i64) -> i64;
    /// Up to `limit` messages with `after < id < before`, newest first when
    /// `newest_first` is set, oldest first otherwise.
    fn range(
        &self,
        target: &str,
        after: i64,
        before: i64,
        limit: usize,
        newest_first: bool,
    ) -> Vec<Entry>;
    /// The time of the newest message in `target`.
    fn latest_time(&self, target: &str) -> Option<i64>;
    /// Deletes messages older than `time`.
    fn prune(&mut self, before_time: i64);
}

/// A message reference in a CHATHISTORY command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ref {
    Time(i64),
    Msgid(String),
}

impl Ref {
    /// Reads `timestamp=…` or `msgid=…`.
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(time) = text.strip_prefix("timestamp=") {
            parse_iso_time(time).map(Self::Time)
        } else {
            text.strip_prefix("msgid=")
                .filter(|id| !id.is_empty())
                .map(|id| Self::Msgid(id.to_string()))
        }
    }
}

/// Which messages a CHATHISTORY command asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    Before(Ref),
    After(Ref),
    Latest(Option<Ref>),
    Around(Ref),
    Between(Ref, Ref),
}

/// Runs a selector against a store. Messages come back oldest first.
pub fn select(store: &dyn History, target: &str, selector: &Selector, limit: usize) -> Vec<Entry> {
    // A reference as the exclusive lower or upper end of a range of ids.
    let lower = |r: &Ref| match r {
        Ref::Msgid(id) => store.id_of(target, id),
        Ref::Time(time) => Some(store.last_id_until(target, *time)),
    };
    let upper = |r: &Ref| match r {
        Ref::Msgid(id) => store.id_of(target, id),
        Ref::Time(time) => Some(store.first_id_from(target, *time)),
    };
    let oldest_first = |mut entries: Vec<Entry>| {
        entries.reverse();
        entries
    };
    match selector {
        Selector::Before(r) => match upper(r) {
            Some(before) => oldest_first(store.range(target, 0, before, limit, true)),
            None => Vec::new(),
        },
        Selector::After(r) => match lower(r) {
            Some(after) => store.range(target, after, i64::MAX, limit, false),
            None => Vec::new(),
        },
        Selector::Latest(None) => oldest_first(store.range(target, 0, i64::MAX, limit, true)),
        Selector::Latest(Some(r)) => match lower(r) {
            Some(after) => oldest_first(store.range(target, after, i64::MAX, limit, true)),
            None => Vec::new(),
        },
        Selector::Around(r) => {
            let Some(center) = upper(r) else {
                return Vec::new();
            };
            let mut entries = oldest_first(store.range(target, 0, center, limit / 2, true));
            let rest = limit - entries.len();
            entries.extend(store.range(target, center - 1, i64::MAX, rest, false));
            entries
        }
        Selector::Between(start, end) => {
            let (Some(start_low), Some(start_high), Some(end_low), Some(end_high)) =
                (lower(start), upper(start), lower(end), upper(end))
            else {
                return Vec::new();
            };
            if start_high <= end_high {
                store.range(target, start_low, end_high, limit, false)
            } else {
                oldest_first(store.range(target, end_low, start_high, limit, true))
            }
        }
    }
}

/// History kept in memory, for tests.
#[derive(Debug, Default)]
pub struct MemoryHistory {
    entries: Vec<Entry>,
    next_id: i64,
}

impl History for MemoryHistory {
    fn append(&mut self, mut entry: Entry) -> i64 {
        self.next_id += 1;
        entry.id = self.next_id;
        self.entries.push(entry);
        self.next_id
    }

    fn id_of(&self, target: &str, msgid: &str) -> Option<i64> {
        self.entries
            .iter()
            .find(|e| e.target == target && e.msgid == msgid)
            .map(|e| e.id)
    }

    fn last_id_until(&self, target: &str, time: i64) -> i64 {
        self.entries
            .iter()
            .filter(|e| e.target == target && e.time <= time)
            .map(|e| e.id)
            .max()
            .unwrap_or(0)
    }

    fn first_id_from(&self, target: &str, time: i64) -> i64 {
        self.entries
            .iter()
            .filter(|e| e.target == target && e.time >= time)
            .map(|e| e.id)
            .min()
            .unwrap_or(i64::MAX)
    }

    fn range(
        &self,
        target: &str,
        after: i64,
        before: i64,
        limit: usize,
        newest_first: bool,
    ) -> Vec<Entry> {
        let matching = self
            .entries
            .iter()
            .filter(|e| e.target == target && e.id > after && e.id < before);
        if newest_first {
            matching.rev().take(limit).cloned().collect()
        } else {
            matching.take(limit).cloned().collect()
        }
    }

    fn latest_time(&self, target: &str) -> Option<i64> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.target == target)
            .map(|e| e.time)
    }

    fn prune(&mut self, before_time: i64) {
        self.entries.retain(|e| e.time >= before_time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> MemoryHistory {
        let mut store = MemoryHistory::default();
        for n in 1..=10 {
            store.append(Entry {
                id: 0,
                target: "#a".into(),
                msgid: format!("m{n}"),
                time: n * 1000,
                source: "x!~x@h".into(),
                command: "PRIVMSG".into(),
                display_target: "#a".into(),
                text: format!("message {n}"),
                tags: String::new(),
            });
        }
        store.append(Entry {
            id: 0,
            target: "#b".into(),
            msgid: "other".into(),
            time: 5500,
            source: "x!~x@h".into(),
            command: "PRIVMSG".into(),
            display_target: "#b".into(),
            text: "elsewhere".into(),
            tags: String::new(),
        });
        store
    }

    fn texts(entries: &[Entry]) -> Vec<i64> {
        entries.iter().map(|e| e.time / 1000).collect()
    }

    fn msgid(id: &str) -> Ref {
        Ref::Msgid(id.into())
    }

    #[test]
    fn reads_references() {
        assert_eq!(Ref::parse("msgid=abc"), Some(msgid("abc")));
        assert_eq!(
            Ref::parse("timestamp=1970-01-01T00:00:01.000Z"),
            Some(Ref::Time(1000))
        );
        assert_eq!(Ref::parse("msgid="), None);
        assert_eq!(Ref::parse("timestamp=soon"), None);
        assert_eq!(Ref::parse("*"), None);
    }

    #[test]
    fn latest_returns_the_newest_oldest_first() {
        let s = store();
        assert_eq!(
            texts(&select(&s, "#a", &Selector::Latest(None), 3)),
            [8, 9, 10]
        );
        assert_eq!(
            texts(&select(&s, "#a", &Selector::Latest(Some(msgid("m8"))), 5)),
            [9, 10]
        );
        assert_eq!(
            texts(&select(
                &s,
                "#a",
                &Selector::Latest(Some(Ref::Time(8000))),
                5
            )),
            [9, 10]
        );
    }

    #[test]
    fn before_and_after_exclude_the_reference() {
        let s = store();
        assert_eq!(
            texts(&select(&s, "#a", &Selector::Before(msgid("m5")), 2)),
            [3, 4]
        );
        assert_eq!(
            texts(&select(&s, "#a", &Selector::Before(Ref::Time(5000)), 2)),
            [3, 4]
        );
        assert_eq!(
            texts(&select(&s, "#a", &Selector::After(msgid("m5")), 2)),
            [6, 7]
        );
        assert_eq!(
            texts(&select(&s, "#a", &Selector::After(Ref::Time(5000)), 2)),
            [6, 7]
        );
        assert_eq!(
            texts(&select(&s, "#a", &Selector::After(Ref::Time(5500)), 2)),
            [6, 7]
        );
    }

    #[test]
    fn around_includes_the_reference() {
        let s = store();
        assert_eq!(
            texts(&select(&s, "#a", &Selector::Around(msgid("m5")), 4)),
            [3, 4, 5, 6]
        );
    }

    #[test]
    fn between_works_in_both_directions() {
        let s = store();
        let forward = Selector::Between(msgid("m2"), msgid("m7"));
        assert_eq!(texts(&select(&s, "#a", &forward, 3)), [3, 4, 5]);
        let backward = Selector::Between(msgid("m7"), msgid("m2"));
        assert_eq!(texts(&select(&s, "#a", &backward, 3)), [4, 5, 6]);
        let by_time = Selector::Between(Ref::Time(2000), Ref::Time(7000));
        assert_eq!(texts(&select(&s, "#a", &by_time, 10)), [3, 4, 5, 6]);
    }

    #[test]
    fn unknown_msgids_and_other_targets_return_nothing() {
        let s = store();
        assert!(select(&s, "#a", &Selector::Before(msgid("nope")), 5).is_empty());
        assert!(select(&s, "#a", &Selector::Before(msgid("other")), 5).is_empty());
        assert!(select(&s, "#c", &Selector::Latest(None), 5).is_empty());
        assert_eq!(s.latest_time("#b"), Some(5500));
    }

    #[test]
    fn prunes_old_messages() {
        let mut s = store();
        s.prune(9000);
        assert_eq!(
            texts(&select(&s, "#a", &Selector::Latest(None), 10)),
            [9, 10]
        );
    }
}
