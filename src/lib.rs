//! Core of Chat App: the IRC protocol, the network connection and the client
//! model. Nothing in this library depends on the user interface, so all of it is
//! covered by unit tests.

pub mod cloud;
pub mod config;
pub mod input;
pub mod irc;
pub mod model;
pub mod net;

/// Name shown to the user and sent in CTCP VERSION replies.
pub const APP_NAME: &str = "Chat App";
/// Application ID used for desktop integration.
pub const APP_ID: &str = "io.github.bobvasic.ChatApp";
/// Version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Identifies one configured network while the app runs.
pub type NetworkId = u32;
