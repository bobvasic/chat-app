//! The IRC protocol: messages, casemapping, server features and text formatting.

pub use irc_proto::{casemap, message};

pub mod ctcp;
pub mod format;
pub mod isupport;

pub use casemap::CaseMapping;
pub use isupport::{ISupport, ModeChange};
pub use message::{Message, ParseError, Source, Tag};
