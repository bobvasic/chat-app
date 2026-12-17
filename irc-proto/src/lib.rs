//! The IRC wire format, shared by the desktop client and the network server:
//! messages with IRCv3 tags, and case-insensitive name comparison.
//!
//! It has no dependencies, so it builds for every target, WebAssembly included.

pub mod casemap;
pub mod message;

pub use casemap::CaseMapping;
pub use message::{Message, ParseError, Source, Tag};
