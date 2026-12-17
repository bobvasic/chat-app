//! Private networks: members-only IRC networks on their own domains, hosted
//! next to the public Chat App network. Each is listed in the deployment's
//! `NETWORKS` setting, keyed by its id, and runs in its own object, with
//! its own members, channels and history. Nothing is shared between
//! networks.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::admin::escape;
use crate::downloads::{self, Platform};
use crate::irc::Config;
use crate::irc::text::valid_channel;

/// One private network, as configured.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NetworkSpec {
    /// A short lowercase identifier, like `raptorlabs`: the setting's key.
    #[serde(default)]
    pub id: String,
    /// The network's name, without spaces, like `RaptorLabs`.
    pub name: String,
    /// The server's host name. Clients connect to `wss://<server>`.
    pub server: String,
    /// Every host name that serves the network, the server's included.
    pub hosts: Vec<String>,
    /// The channel everyone starts in.
    pub lobby: String,
    #[serde(default)]
    pub topic: String,
    /// How long channel history is kept.
    #[serde(default = "default_history_days")]
    pub history_days: i64,
    /// When the network started, for the welcome messages.
    #[serde(default)]
    pub created: String,
}

fn default_history_days() -> i64 {
    30
}

/// Name prefix of the objects that run private networks. The public
/// network's object is called `network`.
const OBJECT_PREFIX: &str = "net:";

impl NetworkSpec {
    /// Whether the settings make sense; networks that don't are skipped.
    pub fn valid(&self) -> bool {
        let id_ok = !self.id.is_empty()
            && self.id.len() <= 32
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        let name_ok = !self.name.is_empty() && !self.name.contains([' ', ',', '"', '\0']);
        id_ok
            && name_ok
            && !self.server.is_empty()
            && self
                .hosts
                .iter()
                .any(|h| h.eq_ignore_ascii_case(&self.server))
            && valid_channel(&self.lobby)
            && (1..=3650).contains(&self.history_days)
    }

    /// The name of the object that runs this network.
    pub fn object_name(&self) -> String {
        format!("{OBJECT_PREFIX}{}", self.id)
    }

    pub fn serves(&self, host: &str) -> bool {
        self.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
    }

    /// What members put in their app as the server.
    pub fn address(&self) -> String {
        format!("wss://{}", self.server)
    }

    /// The secret holding `user:password` for the network's own admin page
    /// at `/admin` on its domains. Without it, the page is off.
    pub fn admin_secret(&self) -> String {
        format!(
            "NETWORK_ADMIN_{}",
            self.id.to_ascii_uppercase().replace('-', "_")
        )
    }

    /// How the server runs: members only, with operators chosen on the
    /// owner's dashboard rather than by password.
    pub fn config(&self, version: &str) -> Config {
        Config {
            server_name: self.server.clone(),
            network_name: self.name.clone(),
            version: format!("chat-app-{version}"),
            created: self.created.clone(),
            motd: vec![
                format!("Welcome to {}.", self.name),
                String::new(),
                format!("This network is for {} members only.", self.name),
                format!("Start in {}, or /join any #channel.", self.lobby),
                format!(
                    "Channels keep {} days of conversation. Private messages are never stored.",
                    self.history_days
                ),
            ],
            password: None,
            oper: None,
            max_per_address: 10,
            permanent_channels: vec![(self.lobby.clone(), self.topic.clone())],
            history_days: self.history_days,
            members_only: true,
            member_host: self.id.clone(),
        }
    }

    /// Settings for an object whose network is no longer configured. It
    /// stays members-only, so its history never becomes public.
    pub fn retired(object_name: &str) -> Option<Self> {
        let id = object_name.strip_prefix(OBJECT_PREFIX)?.to_string();
        Some(Self {
            name: id.clone(),
            server: format!("{id}.invalid"),
            hosts: Vec::new(),
            lobby: "#lobby".into(),
            topic: String::new(),
            history_days: default_history_days(),
            created: String::new(),
            id,
        })
    }
}

/// The valid networks in the setting, which maps ids to networks.
pub fn from_setting(setting: BTreeMap<String, NetworkSpec>) -> Vec<NetworkSpec> {
    setting
        .into_iter()
        .map(|(id, spec)| NetworkSpec { id, ..spec })
        .filter(NetworkSpec::valid)
        .collect()
}

/// The network a host name serves, if any.
pub fn for_host<'a>(specs: &'a [NetworkSpec], host: &str) -> Option<&'a NetworkSpec> {
    specs.iter().find(|spec| spec.serves(host))
}

/// The network an object runs, from the object's name.
pub fn for_object<'a>(specs: &'a [NetworkSpec], object_name: &str) -> Option<&'a NetworkSpec> {
    specs.iter().find(|spec| spec.object_name() == object_name)
}

/// Whether an object's name says it runs a private network.
pub fn is_private_object(object_name: &str) -> bool {
    object_name.starts_with(OBJECT_PREFIX)
}

/// The page people see when they open the network's address in a browser:
/// what it is, Chat App for their computer, and how members connect. No
/// scripts, nothing from elsewhere.
pub fn landing_page(spec: &NetworkSpec, platform: Platform) -> String {
    let name = escape(&spec.name);
    let address = escape(&spec.address());
    let get = downloads::section(platform);
    format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width, initial-scale=1\">\
<meta name=robots content=noindex><meta name=color-scheme content=\"dark light\">\
<title>{name} Chat</title><style>{LANDING_STYLE}</style></head><body><main>\
<p class=mark>{name}</p>\
<h1>{name} Chat</h1>\
<p class=lead>The {name} team's private chat. Members only, encrypted on every connection.</p>\
{get}<section><h2>Connect</h2><dl>\
<dt>Server</dt><dd><code>{address}</code></dd>\
<dt>Account name</dt><dd>Your account name</dd>\
<dt>Password</dt><dd>Your access key</dd></dl>\
<p>In Chat App, choose <b>Add a Network</b>, paste the server address, then fill in \
<b>Account name</b> and <b>Account password</b>. Any IRC app that connects over \
WebSocket and logs in with SASL works too.</p></section>\
<p class=small>No account yet? Ask the {name} team for one. Access keys are personal: \
keep yours to yourself.</p>\
</main></body></html>"
    )
}

const LANDING_STYLE: &str = "
:root{--bg:#0d1117;--fg:#e8edf2;--muted:#9aa7b4;--card:#151b23;--line:#263140;--accent:#4cc38a;--on-accent:#0d1117}
@media (prefers-color-scheme:light){:root{--bg:#f6f8fa;--fg:#14191f;--muted:#57606a;--card:#fff;--line:#d8dee4;--accent:#1a7f4b;--on-accent:#fff}}
*{box-sizing:border-box}html{background:var(--bg)}
body{margin:0;color:var(--fg);font:16px/1.55 system-ui,-apple-system,'Segoe UI',sans-serif}
main{max-width:620px;margin:0 auto;padding:12vh 22px 64px}
.mark{margin:0 0 6px;color:var(--accent);font-weight:700;letter-spacing:.14em;text-transform:uppercase;font-size:13px}
h1{margin:0 0 12px;font-size:clamp(30px,6vw,42px);line-height:1.1;letter-spacing:-.02em}
.lead{margin:0 0 32px;color:var(--muted);font-size:18px}
section{background:var(--card);border:1px solid var(--line);border-radius:14px;padding:6px 22px 18px}
h2{font-size:15px;margin:16px 0 12px;color:var(--muted);font-weight:600}
dl{display:grid;grid-template-columns:max-content 1fr;gap:10px 18px;margin:0 0 16px}
dt{color:var(--muted)}dd{margin:0}
code{font:15px ui-monospace,SFMono-Regular,Menlo,monospace;background:var(--bg);border:1px solid var(--line);border-radius:6px;padding:2px 7px;word-break:break-all}
section p{margin:0;color:var(--muted);font-size:15px}b{color:var(--fg);font-weight:600}
.small{margin-top:22px;color:var(--muted);font-size:14px}
section+section{margin-top:18px}
.buttons{display:flex;flex-wrap:wrap;gap:10px;margin:2px 0 14px}
.button{display:inline-block;padding:11px 20px;border-radius:10px;background:var(--accent);color:var(--on-accent);font-weight:600;text-decoration:none}
.button.quiet{background:transparent;color:var(--fg);border:1px solid var(--line)}
.button:hover{filter:brightness(1.08)}
a:focus-visible{outline:2px solid var(--accent);outline-offset:2px;border-radius:6px}
section p.also{margin-top:12px;font-size:14px}.also a{color:var(--fg)}
@media (max-width:480px){dl{grid-template-columns:1fr;gap:2px}dd{margin-bottom:10px}}
";

/// The networks configured for this deployment.
#[cfg(target_arch = "wasm32")]
pub fn from_env(env: &worker::Env) -> Vec<NetworkSpec> {
    match env.object_var::<BTreeMap<String, NetworkSpec>>("NETWORKS") {
        Ok(setting) => from_setting(setting),
        Err(err) => {
            worker::console_error!(
                "{}",
                serde_json::json!({"event": "networks_unreadable", "error": err.to_string()})
            );
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTING: &str = r##"{"raptorlabs": {"name": "RaptorLabs",
        "server": "irc.raptorlabs.chat", "hosts": ["irc.raptorlabs.chat", "raptorlabs.chat"],
        "lobby": "#raptorlabs", "topic": "Team chat", "created": "2026-12-17"},
        "Not Valid": {"name": "X", "server": "x", "hosts": ["x"], "lobby": "#x"}}"##;

    fn spec() -> NetworkSpec {
        let mut specs = from_setting(serde_json::from_str(SETTING).unwrap());
        assert_eq!(specs.len(), 1, "the network with a bad id is skipped");
        specs.remove(0)
    }

    #[test]
    fn reads_settings_and_finds_networks() {
        let spec = spec();
        assert!(spec.valid());
        assert_eq!(spec.history_days, 30);
        assert_eq!(spec.object_name(), "net:raptorlabs");
        assert_eq!(spec.address(), "wss://irc.raptorlabs.chat");
        assert_eq!(spec.admin_secret(), "NETWORK_ADMIN_RAPTORLABS");
        let dashed = NetworkSpec {
            id: "team-x".into(),
            ..spec.clone()
        };
        assert_eq!(dashed.admin_secret(), "NETWORK_ADMIN_TEAM_X");
        let specs = vec![spec.clone()];
        assert_eq!(for_host(&specs, "RaptorLabs.chat"), Some(&spec));
        assert_eq!(for_host(&specs, "irc.raptorlabs.chat"), Some(&spec));
        assert_eq!(for_host(&specs, "other.workers.dev"), None);
        assert_eq!(for_object(&specs, "net:raptorlabs"), Some(&spec));
        assert_eq!(for_object(&specs, "network"), None);
        assert!(is_private_object("net:raptorlabs"));
        assert!(!is_private_object("network"));
    }

    #[test]
    fn skips_networks_that_make_no_sense() {
        let broken = [
            NetworkSpec {
                id: "Raptor Labs".into(),
                ..spec()
            },
            NetworkSpec {
                name: "Raptor Labs".into(),
                ..spec()
            },
            NetworkSpec {
                lobby: "raptorlabs".into(),
                ..spec()
            },
            NetworkSpec {
                hosts: vec!["raptorlabs.chat".into()],
                ..spec()
            },
            NetworkSpec {
                history_days: 0,
                ..spec()
            },
        ];
        for spec in broken {
            assert!(!spec.valid(), "{spec:?}");
        }
    }

    #[test]
    fn runs_members_only() {
        let config = spec().config("1.2.3");
        assert!(config.members_only);
        assert_eq!(config.member_host, "raptorlabs");
        assert_eq!(config.server_name, "irc.raptorlabs.chat");
        assert_eq!(config.network_name, "RaptorLabs");
        assert_eq!(config.version, "chat-app-1.2.3");
        assert_eq!(config.password, None);
        assert_eq!(config.oper, None);
        assert_eq!(config.history_days, 30);
        assert_eq!(
            config.permanent_channels,
            [("#raptorlabs".to_string(), "Team chat".to_string())]
        );
        assert!(config.motd.iter().any(|line| line.contains("never stored")));
    }

    #[test]
    fn retired_networks_stay_closed() {
        let spec = NetworkSpec::retired("net:old").unwrap();
        assert_eq!(spec.id, "old");
        assert!(spec.config("1").members_only);
        assert_eq!(NetworkSpec::retired("network"), None);
    }

    #[test]
    fn the_landing_page_says_how_to_connect() {
        let page = landing_page(
            &NetworkSpec {
                name: "Raptor<Labs>".into(),
                ..spec()
            },
            Platform::Mac,
        );
        assert!(page.contains("<code>wss://irc.raptorlabs.chat</code>"));
        assert!(page.contains("Raptor&lt;Labs&gt; Chat"));
        assert!(!page.contains("<script"));
        assert!(page.contains("noindex"));
        // Chat App comes before the connection details.
        let get = page.find("Get Chat App").unwrap();
        assert!(get < page.find("<h2>Connect").unwrap());
        assert!(page.contains("Download for Mac"));
    }
}
