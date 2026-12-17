//! Settings kept between sessions, stored as TOML in the user's config folder.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::net::{ChannelJoin, Registration, Sasl, ServerAddress};

const HEADER: &str = "# Chat App settings.\n\
# Passwords are stored in this file as plain text; only your user account can read it.\n\n";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub preferences: Preferences,
    #[serde(rename = "network")]
    pub networks: Vec<NetworkConfig>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub show_timestamps: bool,
    pub show_joins_parts: bool,
    pub notifications: bool,
    /// Font for messages, as a font description like "Monospace 11". Empty
    /// means the system font.
    pub font: String,
    pub window_width: i32,
    pub window_height: i32,
    pub window_maximized: bool,
    /// Address of the cloud companion service; empty turns cloud features off.
    pub cloud_url: String,
    /// This computer's token for the cloud service.
    pub cloud_token: String,
    /// Language for summaries and translations, in words, like "English".
    pub language: String,
    /// Show what links point to, under the messages that contain them.
    pub link_previews: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            show_timestamps: true,
            show_joins_parts: true,
            notifications: true,
            font: String::new(),
            window_width: 1100,
            window_height: 720,
            window_maximized: false,
            cloud_url: String::new(),
            cloud_token: String::new(),
            language: "English".to_string(),
            link_previews: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub accept_invalid_certs: bool,
    pub nickname: String,
    pub username: String,
    pub realname: String,
    pub server_password: String,
    pub sasl_account: String,
    pub sasl_password: String,
    /// Channels to join, as `#channel` or `#channel key`.
    pub channels: Vec<String>,
    pub autoconnect: bool,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            port: 6697,
            tls: true,
            accept_invalid_certs: false,
            nickname: String::new(),
            username: String::new(),
            realname: String::new(),
            server_password: String::new(),
            sasl_account: String::new(),
            sasl_password: String::new(),
            channels: Vec::new(),
            autoconnect: true,
        }
    }
}

impl NetworkConfig {
    /// The name shown in the sidebar: the chosen name, or else the server's name.
    pub fn display_name(&self) -> String {
        let name = self.name.trim();
        if !name.is_empty() {
            return name.to_string();
        }
        match ServerAddress::from_url(&self.host) {
            Some(address) => address.host,
            None => self.host.trim().to_string(),
        }
    }

    /// Whether the server is given as a WebSocket address (`wss://…`), which
    /// sets the port and encryption itself.
    pub fn is_websocket(&self) -> bool {
        is_websocket_address(&self.host)
    }

    pub fn address(&self) -> ServerAddress {
        if let Some(mut address) = ServerAddress::from_url(&self.host) {
            address.accept_invalid_certs = self.accept_invalid_certs;
            return address;
        }
        ServerAddress {
            host: self.host.trim().to_string(),
            port: self.port,
            tls: self.tls,
            accept_invalid_certs: self.accept_invalid_certs,
            websocket: None,
        }
    }

    pub fn registration(&self) -> Registration {
        let nick = self.nickname.trim().to_string();
        let username = match self.username.trim() {
            "" => sanitize_username(&nick),
            username => sanitize_username(username),
        };
        let realname = match self.realname.trim() {
            "" => nick.clone(),
            realname => realname.to_string(),
        };
        let sasl =
            (!self.sasl_account.trim().is_empty() && !self.sasl_password.is_empty()).then(|| {
                Sasl {
                    account: self.sasl_account.trim().to_string(),
                    password: self.sasl_password.clone(),
                }
            });
        Registration {
            nick,
            username,
            realname,
            password: (!self.server_password.is_empty()).then(|| self.server_password.clone()),
            sasl,
            channels: self
                .channels
                .iter()
                .filter_map(|entry| ChannelJoin::parse(entry))
                .collect(),
        }
    }

    /// Why these settings can't be used, if they can't.
    pub fn problem(&self) -> Option<&'static str> {
        let host = self.host.trim();
        if host.is_empty() {
            Some("Enter the server address")
        } else if host.contains(char::is_whitespace) {
            Some("The server address can't contain spaces")
        } else if self.is_websocket() && ServerAddress::from_url(host).is_none() {
            Some("Enter a WebSocket address like wss://example.org/irc")
        } else if self.port == 0 {
            Some("Enter a port between 1 and 65535")
        } else if !is_valid_nick(self.nickname.trim()) {
            Some("Nicknames start with a letter and use letters, digits and - _ [ ] { } \\ | ^ `")
        } else {
            None
        }
    }
}

/// Whether a server address is a WebSocket URL rather than a host name.
pub fn is_websocket_address(host: &str) -> bool {
    let host = host.trim().to_ascii_lowercase();
    host.starts_with("wss://") || host.starts_with("ws://")
}

/// The Chat App network's address on a cloud service: `https://service`
/// becomes `wss://service/irc`.
pub fn network_address(cloud_url: &str) -> Option<String> {
    let url = cloud_url.trim().trim_end_matches('/');
    let (scheme, host) = url.split_once("://")?;
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "https" => "wss",
        "http" => "ws",
        _ => return None,
    };
    let host = host.split('/').next().unwrap_or_default();
    (!host.is_empty() && !host.contains(char::is_whitespace))
        .then(|| format!("{scheme}://{host}/irc"))
}

/// Whether a nickname follows the classic IRC rules.
pub fn is_valid_nick(nick: &str) -> bool {
    let special = |c: char| "[]\\`_^{|}".contains(c);
    let mut chars = nick.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || special(first))
        && chars.all(|c| c.is_ascii_alphanumeric() || special(c) || c == '-')
}

/// Turns a comma-separated channel list, as typed in the settings, into
/// entries; channel names typed without `#` get one.
pub fn parse_channel_list(text: &str) -> Vec<String> {
    text.split(',')
        .filter_map(|entry| {
            let mut parts = entry.split_whitespace();
            let name = parts.next()?;
            let name = if name.starts_with(['#', '&', '!', '+']) {
                name.to_string()
            } else {
                format!("#{name}")
            };
            Some(match parts.next() {
                Some(key) => format!("{name} {key}"),
                None => name,
            })
        })
        .collect()
}

/// A username (ident) the server will accept.
fn sanitize_username(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(16)
        .collect();
    if clean.is_empty() {
        "user".to_string()
    } else {
        clean
    }
}

impl Config {
    /// Reads the settings. A missing file gives the defaults.
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string())),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        }
    }

    /// Writes the settings atomically. The file is readable only by the user,
    /// because it can hold passwords.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(|err| io::Error::other(err.to_string()))?;
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("the settings path has no folder"))?;
        fs::create_dir_all(dir)?;
        let temporary = path.with_extension("toml.tmp");
        let _ = fs::remove_file(&temporary);
        {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temporary)?;
            file.write_all(HEADER.as_bytes())?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(&temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Config {
        Config {
            preferences: Preferences {
                show_timestamps: false,
                font: "Monospace 11".into(),
                ..Preferences::default()
            },
            networks: vec![NetworkConfig {
                name: "Example".into(),
                host: "irc.example.net".into(),
                nickname: "alice".into(),
                sasl_account: "alice".into(),
                sasl_password: "secret".into(),
                channels: vec!["#rust".into(), "#private key".into()],
                ..NetworkConfig::default()
            }],
        }
    }

    #[test]
    fn saves_and_loads_with_private_permissions() {
        let dir = std::env::temp_dir().join(format!("chat-app-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        let config = sample();
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# Chat App settings."));
        assert!(text.contains("[[network]]"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_gives_defaults_and_bad_file_an_error() {
        let dir =
            std::env::temp_dir().join(format!("chat-app-test-missing-{}", std::process::id()));
        assert_eq!(
            Config::load(&dir.join("none.toml")).unwrap(),
            Config::default()
        );
        fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.toml");
        fs::write(&bad, "[[network]]\nport = \"not a number\"").unwrap();
        assert_eq!(
            Config::load(&bad).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn understands_websocket_addresses() {
        let network = NetworkConfig {
            host: "wss://chat.example.org/irc".into(),
            port: 6667,
            tls: false,
            accept_invalid_certs: true,
            nickname: "bob".into(),
            ..NetworkConfig::default()
        };
        assert!(network.is_websocket());
        assert_eq!(network.display_name(), "chat.example.org");
        let address = network.address();
        assert_eq!((address.port, address.tls), (443, true));
        assert!(address.accept_invalid_certs);
        assert_eq!(address.websocket.as_deref(), Some("/irc"));
        assert_eq!(network.problem(), None);

        let broken = NetworkConfig {
            host: "wss://:99/irc".into(),
            ..network.clone()
        };
        assert_eq!(
            broken.problem(),
            Some("Enter a WebSocket address like wss://example.org/irc")
        );
        let named = NetworkConfig {
            name: "Chat App".into(),
            ..network
        };
        assert_eq!(named.display_name(), "Chat App");
    }

    #[test]
    fn finds_the_network_on_the_cloud_service() {
        assert_eq!(
            network_address("https://cloud.example.org/").as_deref(),
            Some("wss://cloud.example.org/irc")
        );
        assert_eq!(
            network_address("http://127.0.0.1:8787").as_deref(),
            Some("ws://127.0.0.1:8787/irc")
        );
        assert_eq!(network_address(""), None);
        assert_eq!(network_address("ftp://example.org"), None);
        assert_eq!(network_address("https://"), None);
    }

    #[test]
    fn fills_in_missing_fields() {
        let config: Config =
            toml::from_str("[[network]]\nhost = \"irc.example.net\"\nnickname = \"bob\"\n")
                .unwrap();
        let network = &config.networks[0];
        assert_eq!(network.port, 6697);
        assert!(network.tls && network.autoconnect);
        assert_eq!(network.display_name(), "irc.example.net");
        assert!(config.preferences.show_timestamps);
    }

    #[test]
    fn builds_the_registration() {
        let registration = sample().networks[0].registration();
        assert_eq!(registration.nick, "alice");
        assert_eq!(registration.username, "alice");
        assert_eq!(registration.realname, "alice");
        assert_eq!(registration.password, None);
        assert_eq!(registration.sasl.unwrap().password, "secret");
        assert_eq!(registration.channels[1].key.as_deref(), Some("key"));

        let odd = NetworkConfig {
            nickname: "[x]".into(),
            username: "not valid!".into(),
            ..NetworkConfig::default()
        };
        assert_eq!(odd.registration().username, "notvalid");
        let empty = NetworkConfig {
            nickname: "[]".into(),
            ..NetworkConfig::default()
        };
        assert_eq!(empty.registration().username, "user");
    }

    #[test]
    fn validates_settings() {
        let mut network = sample().networks.remove(0);
        assert_eq!(network.problem(), None);
        network.nickname = "1abc".into();
        assert!(network.problem().is_some());
        network.nickname = "abc".into();
        network.host = "irc example".into();
        assert!(network.problem().is_some());
        assert!(is_valid_nick("[away]`nick-1"));
        assert!(!is_valid_nick("-dash"));
        assert!(!is_valid_nick("with space"));
        assert!(!is_valid_nick(""));
    }

    #[test]
    fn parses_channel_lists() {
        assert_eq!(
            parse_channel_list("#rust, linux ,  #private key,,"),
            ["#rust", "#linux", "#private key"]
        );
    }
}
