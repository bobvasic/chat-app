//! The owner dashboard: who is on the chat network, then requests, AI cost,
//! speed, errors and devices, with forms to add and revoke device tokens.
//! Plain HTML, no scripts.

use crate::irc::Report;
use crate::store::{DayRow, Stats, Totals, format_utc, neurons_to_usd};

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn usd(neurons: f64) -> String {
    let dollars = neurons_to_usd(neurons);
    if dollars > 0.0 && dollars < 0.0001 {
        "<$0.0001".to_string()
    } else if dollars > 0.0 && dollars < 0.01 {
        format!("${dollars:.4}")
    } else {
        format!("${dollars:.2}")
    }
}

/// The last `count` days up to `now`, oldest first, with each day's requests
/// and neurons (zero for days without requests).
fn last_days(days: &[DayRow], now: i64, count: i64) -> Vec<(String, i64, f64)> {
    (0..count)
        .rev()
        .map(|back| {
            let day = format_utc(now - back * 86_400)[..10].to_string();
            let found = days.iter().find(|row| row.day == day);
            (
                day,
                found.map_or(0, |row| row.requests),
                found.map_or(0.0, |row| row.neurons),
            )
        })
        .collect()
}

fn card(label: &str, value: &str, note: &str) -> String {
    format!(
        "<div class=card><div class=label>{}</div><div class=value>{}</div><div class=note>{}</div></div>",
        escape(label),
        escape(value),
        escape(note)
    )
}

fn window_cards(title: &str, totals: &Totals) -> String {
    let errors = totals.errors.unwrap_or(0);
    format!(
        "<h2>{}</h2><div class=cards>{}{}{}{}</div>",
        escape(title),
        card("Requests", &totals.requests.to_string(), ""),
        card(
            "AI cost",
            &usd(totals.neurons),
            &format!("{:.0} neurons", totals.neurons)
        ),
        card("Average time", &format!("{:.0} ms", totals.avg_latency), ""),
        card(
            "Errors",
            &errors.to_string(),
            &if totals.requests > 0 {
                format!(
                    "{:.1}% of requests",
                    errors as f64 * 100.0 / totals.requests as f64
                )
            } else {
                String::new()
            }
        ),
    )
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// The chat network: who is online, the busiest channels and how much is said.
fn network_section(network: Option<(&Report, &str)>) -> String {
    let mut out = String::from("<h2>Chat network</h2>");
    let Some((report, address)) = network else {
        out.push_str("<p class=empty>The network did not answer. Reload in a moment.</p>");
        return out;
    };
    let stats = &report.stats;
    out.push_str(&format!(
        "<p class=small>Chat App connects to <code>{}</code></p><div class=cards>",
        escape(address)
    ));
    let connecting = if stats.unregistered > 0 {
        format!("{} still connecting", stats.unregistered)
    } else {
        String::new()
    };
    out.push_str(&card("Online now", &stats.users.to_string(), &connecting));
    out.push_str(&card(
        "Peak",
        &stats.max_users.to_string(),
        "most online at once",
    ));
    out.push_str(&card(
        "Channels",
        &stats.channels.to_string(),
        "with people in them",
    ));
    out.push_str(&card(
        "Messages (24 hours)",
        &report.messages_day.to_string(),
        &format!(
            "{} kept as history · {}",
            report.messages_stored,
            size(report.storage_bytes)
        ),
    ));
    out.push_str("</div>");
    if report.channels.is_empty() {
        out.push_str("<p class=empty>No channels yet.</p>");
    } else {
        out.push_str("<table><tr><th>Channel</th><th>People</th><th>Topic</th><th></th></tr>");
        for channel in report.channels.iter().take(25) {
            let name = if channel.secret {
                format!(
                    "{} <span class=muted>(secret)</span>",
                    escape(&channel.name)
                )
            } else {
                escape(&channel.name)
            };
            out.push_str(&format!(
                "<tr><td>{name}</td><td>{}</td><td class=wrap>{}</td><td>{}</td></tr>",
                channel.users,
                escape(&channel.topic),
                clear_history_form(&channel.name, false)
            ));
        }
        out.push_str("</table>");
    }
    out.push_str(&clear_history_form("", true));
    out
}

/// A button that deletes a channel's history; with `ask`, a field for the
/// channel name too, for channels that are empty now.
fn clear_history_form(channel: &str, ask: bool) -> String {
    let field = if ask {
        "<input name=channel maxlength=50 placeholder=\"#channel\" required>".to_string()
    } else {
        format!(
            "<input type=hidden name=channel value=\"{}\">",
            escape(channel)
        )
    };
    let class = if ask { "add" } else { "inline" };
    format!(
        "<form method=post action=\"/admin/network/clear-history\" class={class}>{field}\
         <button class=danger>Clear history</button></form>"
    )
}

/// The whole dashboard. `network` is the chat network's report and the
/// address clients use; `new_token` is a device just created, whose token
/// is shown once.
pub fn page(
    stats: &Stats,
    model: &str,
    version: &str,
    network: Option<(&Report, &str)>,
    new_token: Option<(&str, &str)>,
    now: i64,
) -> String {
    let mut body = String::new();
    body.push_str(&format!(
        "<header><h1>Chat App Cloud</h1><p>Version {} · model {} · {}</p></header>",
        escape(version),
        escape(model),
        escape(&format_utc(now))
    ));

    if let Some((name, token)) = new_token {
        body.push_str(&format!(
            "<section class=token><h2>Token for {}</h2><p>Copy it now: it is shown only this once. \
             In Chat App, open Preferences and paste it under Cloud.</p><code>{}</code></section>",
            escape(name),
            escape(token)
        ));
    }

    body.push_str(&network_section(network));
    body.push_str(&window_cards("AI features, last 24 hours", &stats.day));
    if let Some(p95) = stats.p95_latency_day {
        body.push_str(&format!(
            "<p class=small>95% of today's requests took {p95} ms or less.</p>"
        ));
    }
    body.push_str(&window_cards("Last 7 days", &stats.week));
    body.push_str(&window_cards("Last 30 days", &stats.month));

    // Requests per day, as bars: always the last 14 days, quiet days included.
    body.push_str("<h2>Daily requests (14 days)</h2>");
    if stats.days.is_empty() {
        body.push_str("<p class=empty>No requests yet.</p>");
    } else {
        let days = last_days(&stats.days, now, 14);
        let max = days
            .iter()
            .map(|(_, requests, _)| *requests)
            .max()
            .unwrap_or(1)
            .max(1);
        body.push_str("<div class=bars>");
        for (day, requests, neurons) in &days {
            let height = if *requests == 0 {
                0.0
            } else {
                (*requests as f64 / max as f64 * 100.0).max(3.0)
            };
            body.push_str(&format!(
                "<div class=bar title=\"{} · {requests} requests · {}\"><span style=\"height:{height:.0}%\"></span><em>{}</em></div>",
                escape(day),
                usd(*neurons),
                escape(day.get(5..).unwrap_or(day))
            ));
        }
        body.push_str("</div>");
    }

    body.push_str("<h2>Features (30 days)</h2>");
    if stats.features.is_empty() {
        body.push_str("<p class=empty>No requests yet.</p>");
    } else {
        body.push_str(
            "<table><tr><th>Feature</th><th>Requests</th><th>Errors</th><th>Average time</th>\
             <th>Tokens in</th><th>Tokens out</th><th>AI cost</th></tr>",
        );
        for row in &stats.features {
            body.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{:.0} ms</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&row.feature),
                row.requests,
                row.errors,
                row.avg_latency,
                row.input_tokens,
                row.output_tokens,
                usd(row.neurons)
            ));
        }
        body.push_str("</table>");
    }

    body.push_str("<h2>Devices</h2>");
    if stats.devices.is_empty() {
        body.push_str(
            "<p class=empty>No devices yet. Add one below to get a token for Chat App.</p>",
        );
    } else {
        body.push_str(
            "<table><tr><th>Name</th><th>Added</th><th>Last seen</th><th>Requests (30 days)</th>\
             <th>AI cost (30 days)</th><th></th></tr>",
        );
        for device in &stats.devices {
            let action = if device.revoked_at.is_some() {
                "<span class=muted>Revoked</span>".to_string()
            } else {
                format!(
                    "<form method=post action=\"/admin/devices/{}/revoke\"><button class=danger>Revoke</button></form>",
                    device.id
                )
            };
            body.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{action}</td></tr>",
                escape(&device.name),
                format_utc(device.created_at),
                device
                    .last_seen_at
                    .map(format_utc)
                    .unwrap_or_else(|| "never".into()),
                device.requests,
                usd(device.neurons)
            ));
        }
        body.push_str("</table>");
    }
    body.push_str(
        "<form method=post action=\"/admin/devices\" class=add>\
         <input name=name maxlength=60 placeholder=\"Device name, like ThinkPad\" required>\
         <button>Add device</button></form>",
    );

    body.push_str("<h2>Recent requests</h2>");
    if stats.recent.is_empty() {
        body.push_str("<p class=empty>No requests yet.</p>");
    } else {
        body.push_str(
            "<table><tr><th>Time</th><th>Device</th><th>Feature</th><th>Status</th><th>Time taken</th>\
             <th>Tokens</th><th>AI cost</th></tr>",
        );
        for row in &stats.recent {
            let status_class = if row.status >= 400 { "bad" } else { "ok" };
            body.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td class={status_class}>{}</td><td>{} ms</td><td>{} / {}</td><td>{}</td></tr>",
                format_utc(row.created_at),
                escape(row.device.as_deref().unwrap_or("—")),
                escape(&row.feature),
                row.status,
                row.latency_ms,
                row.input_tokens.unwrap_or(0),
                row.output_tokens.unwrap_or(0),
                usd(row.neurons.unwrap_or(0.0))
            ));
        }
        body.push_str("</table>");
    }

    body.push_str(
        "<footer>AI cost uses the list price of $0.011 per 1,000 neurons, before the daily free \
         allowance. Neuron counts are exact, as reported for each request.</footer>",
    );

    format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width, initial-scale=1\">\
         <meta name=robots content=noindex><title>Chat App Cloud</title><style>{STYLE}</style></head>\
         <body><main>{body}</main></body></html>"
    )
}

const STYLE: &str = "
:root{color-scheme:light dark;--bg:#fafafa;--fg:#1e1e1e;--card:#fff;--muted:#6f6f6f;--line:#e3e3e3;--accent:#1c71d8;--bad:#c01c28;--ok:#1b8553}
@media (prefers-color-scheme:dark){:root{--bg:#1e1e1e;--fg:#f2f2f2;--card:#2a2a2a;--muted:#a0a0a0;--line:#3a3a3a;--accent:#78aeed;--bad:#ff7b63;--ok:#8ff0a4}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.45 system-ui,sans-serif}
main{max-width:1100px;margin:0 auto;padding:24px 16px 48px}
h1{margin:0;font-size:26px}h2{font-size:17px;margin:28px 0 10px}header p,.small,.muted,footer{color:var(--muted)}
.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:10px}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:12px 14px}
.label{color:var(--muted);font-size:13px}.value{font-size:24px;font-weight:700}.note{color:var(--muted);font-size:12px;min-height:16px}
table{width:100%;border-collapse:collapse;background:var(--card);border:1px solid var(--line);border-radius:12px;overflow:hidden;font-size:14px}
th,td{text-align:left;padding:8px 10px;border-bottom:1px solid var(--line);white-space:nowrap}th{color:var(--muted);font-weight:600}
td.bad{color:var(--bad);font-weight:700}td.ok{color:var(--ok)}
.bars{display:flex;align-items:flex-end;gap:6px;height:140px;background:var(--card);border:1px solid var(--line);border-radius:12px;padding:12px 12px 26px}
.bar{flex:1;height:100%;display:flex;align-items:flex-end;position:relative}.bar span{display:block;width:100%;background:var(--accent);border-radius:4px 4px 0 0}
.bar em{position:absolute;bottom:-20px;left:0;right:0;text-align:center;font-style:normal;font-size:11px;color:var(--muted)}
form{margin:0}form.add{display:flex;gap:8px;margin-top:10px}
input{flex:1;max-width:360px;padding:8px 10px;border-radius:8px;border:1px solid var(--line);background:var(--card);color:var(--fg);font:inherit}
button{padding:7px 14px;border-radius:8px;border:0;background:var(--accent);color:#fff;font:inherit;font-weight:600;cursor:pointer}
button.danger{background:var(--bad)}
.token{background:var(--card);border:2px solid var(--accent);border-radius:12px;padding:4px 16px 14px}
.token code{display:block;font-size:15px;word-break:break-all;padding:10px;border-radius:8px;background:var(--bg)}
.empty{color:var(--muted)}footer{margin-top:36px;font-size:13px}td.wrap{white-space:normal}form.inline button{padding:4px 10px;font-size:13px}.cards+table{margin-top:10px}
@media (max-width:700px){table{display:block;overflow-x:auto}}
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{DeviceRow, FeatureRow, RecentRow};

    #[test]
    fn fills_in_quiet_days() {
        let days = vec![DayRow {
            day: "2026-12-16".into(),
            requests: 5,
            neurons: 2.0,
        }];
        // 2026-12-17 12:00 UTC
        let filled = last_days(&days, 1_797_508_800, 3);
        assert_eq!(
            filled
                .iter()
                .map(|(day, requests, _)| (day.as_str(), *requests))
                .collect::<Vec<_>>(),
            [("2026-12-15", 0), ("2026-12-16", 5), ("2026-12-17", 0)]
        );
    }

    #[test]
    fn escapes_html() {
        assert_eq!(
            escape("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn formats_money() {
        assert_eq!(usd(0.0), "$0.00");
        assert_eq!(usd(100.0), "$0.0011");
        assert_eq!(usd(1.0), "<$0.0001");
        assert_eq!(usd(100_000.0), "$1.10");
    }

    #[test]
    fn renders_an_empty_dashboard() {
        let html = page(&Stats::default(), "model-x", "0.1.0", None, None, 0);
        assert!(html.contains("No devices yet"));
        assert!(html.contains("model-x"));
        assert!(html.contains("The network did not answer"));
        assert!(!html.contains("Token for"));
    }

    #[test]
    fn shows_the_chat_network() {
        use crate::irc::{ChannelSummary, Stats as NetworkStats};
        let report = Report {
            stats: NetworkStats {
                users: 3,
                unregistered: 1,
                max_users: 9,
                channels: 2,
                ..NetworkStats::default()
            },
            channels: vec![ChannelSummary {
                name: "#rust".into(),
                users: 2,
                topic: "<b>crabs</b>".into(),
                secret: true,
            }],
            messages_day: 42,
            messages_stored: 1234,
            storage_bytes: 56_000,
            ..Report::default()
        };
        let html = page(
            &Stats::default(),
            "m",
            "1",
            Some((&report, "wss://example.test/irc")),
            None,
            0,
        );
        assert!(html.contains("wss://example.test/irc"));
        assert!(html.contains("1 still connecting"));
        assert!(html.contains("1234 kept as history · 56 KB"));
        assert!(html.contains("#rust <span class=muted>(secret)</span>"));
        assert!(html.contains("&lt;b&gt;crabs&lt;/b&gt;"));
        assert!(html.contains("<input type=hidden name=channel value=\"#rust\">"));
        assert!(html.contains("placeholder=\"#channel\""));
        assert_eq!(size(999), "999 B");
        assert_eq!(size(2_500_000), "2.5 MB");
    }

    #[test]
    fn renders_data_escaped_and_shows_new_tokens_once() {
        let stats = Stats {
            features: vec![FeatureRow {
                feature: "summarize".into(),
                requests: 3,
                errors: 1,
                neurons: 12.5,
                avg_latency: 840.0,
                input_tokens: 900,
                output_tokens: 120,
            }],
            devices: vec![DeviceRow {
                id: 7,
                name: "<script>".into(),
                created_at: 0,
                last_seen_at: None,
                revoked_at: None,
                requests: 3,
                neurons: 12.5,
            }],
            recent: vec![RecentRow {
                created_at: 0,
                device: Some("laptop".into()),
                feature: "translate".into(),
                status: 502,
                latency_ms: 1200,
                input_tokens: None,
                output_tokens: None,
                neurons: None,
                model: None,
            }],
            ..Stats::default()
        };
        let html = page(&stats, "m", "1", None, Some(("ThinkPad", "cat_secret")), 0);
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("/admin/devices/7/revoke"));
        assert!(html.contains("cat_secret"));
        assert!(html.contains("<td class=bad>502</td>"));
    }
}
