//! The IRC protocol: messages, casemapping, server features and text formatting.

pub mod casemap;
pub mod ctcp;
pub mod format;
pub mod isupport;
pub mod message;

pub use casemap::CaseMapping;
pub use isupport::{ISupport, ModeChange};
pub use message::{Message, ParseError, Source, Tag};
