//! Devices and usage records in the database, and the numbers the owner
//! dashboard shows. Every request is recorded with its exact AI usage.

use serde::Deserialize;

/// Workers AI list price: US dollars per 1,000 neurons.
pub const USD_PER_1000_NEURONS: f64 = 0.011;

pub fn neurons_to_usd(neurons: f64) -> f64 {
    neurons * USD_PER_1000_NEURONS / 1000.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct Device {
    pub id: i64,
    pub name: String,
}

/// One handled request.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub device_id: Option<i64>,
    pub feature: &'static str,
    pub status: u16,
    pub latency_ms: u64,
    pub model: String,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub neurons: f64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Totals {
    pub requests: i64,
    #[serde(default)]
    pub errors: Option<i64>,
    #[serde(default)]
    pub neurons: f64,
    #[serde(default)]
    pub avg_latency: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FeatureRow {
    pub feature: String,
    pub requests: i64,
    pub errors: i64,
    pub neurons: f64,
    pub avg_latency: f64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceRow {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub requests: i64,
    pub neurons: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DayRow {
    pub day: String,
    pub requests: i64,
    pub neurons: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RecentRow {
    pub created_at: i64,
    pub device: Option<String>,
    pub feature: String,
    pub status: i64,
    pub latency_ms: i64,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub neurons: Option<f64>,
    pub model: Option<String>,
}

/// Everything the dashboard shows.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub day: Totals,
    pub week: Totals,
    pub month: Totals,
    pub p95_latency_day: Option<i64>,
    pub features: Vec<FeatureRow>,
    pub devices: Vec<DeviceRow>,
    pub days: Vec<DayRow>,
    pub recent: Vec<RecentRow>,
}

/// "2026-12-17 03:45 UTC" from seconds since the epoch.
pub fn format_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60
    )
}

#[cfg(target_arch = "wasm32")]
pub use runtime::*;

#[cfg(target_arch = "wasm32")]
mod runtime {
    use super::{DayRow, Device, DeviceRow, FeatureRow, RecentRow, Stats, Totals, Usage};
    use serde::Deserialize;
    use wasm_bindgen::JsValue;
    use worker::{D1Database, Result};

    fn number(value: i64) -> JsValue {
        JsValue::from_f64(value as f64)
    }

    pub async fn device_for_token(db: &D1Database, token_hash: &str) -> Result<Option<Device>> {
        db.prepare("SELECT id, name FROM devices WHERE token_hash = ?1 AND revoked_at IS NULL")
            .bind(&[token_hash.into()])?
            .first::<Device>(None)
            .await
    }

    pub async fn touch_device(db: &D1Database, id: i64, now: i64) -> Result<()> {
        db.prepare("UPDATE devices SET last_seen_at = ?1 WHERE id = ?2")
            .bind(&[number(now), number(id)])?
            .run()
            .await?;
        Ok(())
    }

    pub async fn create_device(
        db: &D1Database,
        name: &str,
        token_hash: &str,
        now: i64,
    ) -> Result<()> {
        db.prepare("INSERT INTO devices (name, token_hash, created_at) VALUES (?1, ?2, ?3)")
            .bind(&[name.into(), token_hash.into(), number(now)])?
            .run()
            .await?;
        Ok(())
    }

    pub async fn revoke_device(db: &D1Database, id: i64, now: i64) -> Result<()> {
        db.prepare("UPDATE devices SET revoked_at = ?1 WHERE id = ?2 AND revoked_at IS NULL")
            .bind(&[number(now), number(id)])?
            .run()
            .await?;
        Ok(())
    }

    pub async fn record_usage(db: &D1Database, usage: &Usage) -> Result<()> {
        db.prepare(
            "INSERT INTO usage (device_id, feature, status, latency_ms, model, input_tokens, output_tokens, neurons, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .bind(&[
            usage.device_id.map_or(JsValue::NULL, number),
            usage.feature.into(),
            JsValue::from_f64(f64::from(usage.status)),
            JsValue::from_f64(usage.latency_ms as f64),
            if usage.model.is_empty() { JsValue::NULL } else { usage.model.as_str().into() },
            JsValue::from_f64(f64::from(usage.input_tokens)),
            JsValue::from_f64(f64::from(usage.output_tokens)),
            JsValue::from_f64(usage.neurons),
            number(usage.created_at),
        ])?
        .run()
        .await?;
        Ok(())
    }

    async fn totals(db: &D1Database, since: i64) -> Result<Totals> {
        Ok(db
            .prepare(
                "SELECT COUNT(*) AS requests, SUM(status >= 400) AS errors, \
                 COALESCE(SUM(neurons), 0) AS neurons, COALESCE(AVG(latency_ms), 0) AS avg_latency \
                 FROM usage WHERE created_at >= ?1",
            )
            .bind(&[number(since)])?
            .first::<Totals>(None)
            .await?
            .unwrap_or_default())
    }

    async fn rows<T: for<'de> Deserialize<'de>>(
        db: &D1Database,
        sql: &str,
        since: i64,
    ) -> Result<Vec<T>> {
        db.prepare(sql)
            .bind(&[number(since)])?
            .all()
            .await?
            .results::<T>()
    }

    pub async fn stats(db: &D1Database, now: i64) -> Result<Stats> {
        let day_ago = now - 86_400;
        let month_ago = now - 30 * 86_400;
        let day = totals(db, day_ago).await?;
        let p95_offset = ((day.requests as f64) * 0.95).floor() as i64;
        #[derive(Deserialize)]
        struct Latency {
            latency_ms: i64,
        }
        let p95_latency_day = if day.requests > 0 {
            db.prepare("SELECT latency_ms FROM usage WHERE created_at >= ?1 ORDER BY latency_ms LIMIT 1 OFFSET ?2")
                .bind(&[number(day_ago), number(p95_offset.min(day.requests - 1))])?
                .first::<Latency>(None)
                .await?
                .map(|row| row.latency_ms)
        } else {
            None
        };
        Ok(Stats {
            day,
            week: totals(db, now - 7 * 86_400).await?,
            month: totals(db, month_ago).await?,
            p95_latency_day,
            features: rows::<FeatureRow>(
                db,
                "SELECT feature, COUNT(*) AS requests, SUM(status >= 400) AS errors, \
                 COALESCE(SUM(neurons), 0) AS neurons, COALESCE(AVG(latency_ms), 0) AS avg_latency, \
                 COALESCE(SUM(input_tokens), 0) AS input_tokens, COALESCE(SUM(output_tokens), 0) AS output_tokens \
                 FROM usage WHERE created_at >= ?1 GROUP BY feature ORDER BY requests DESC",
                month_ago,
            )
            .await?,
            devices: rows::<DeviceRow>(
                db,
                "SELECT d.id, d.name, d.created_at, d.last_seen_at, d.revoked_at, \
                 COUNT(u.id) AS requests, COALESCE(SUM(u.neurons), 0) AS neurons \
                 FROM devices d LEFT JOIN usage u ON u.device_id = d.id AND u.created_at >= ?1 \
                 GROUP BY d.id ORDER BY d.revoked_at IS NOT NULL, d.created_at DESC",
                month_ago,
            )
            .await?,
            days: rows::<DayRow>(
                db,
                "SELECT strftime('%Y-%m-%d', created_at, 'unixepoch') AS day, COUNT(*) AS requests, \
                 COALESCE(SUM(neurons), 0) AS neurons FROM usage WHERE created_at >= ?1 GROUP BY day ORDER BY day",
                now - 14 * 86_400,
            )
            .await?,
            recent: rows::<RecentRow>(
                db,
                "SELECT u.created_at, d.name AS device, u.feature, u.status, u.latency_ms, \
                 u.input_tokens, u.output_tokens, u.neurons, u.model \
                 FROM usage u LEFT JOIN devices d ON d.id = u.device_id \
                 WHERE u.created_at >= ?1 ORDER BY u.id DESC LIMIT 40",
                month_ago,
            )
            .await?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_utc_times() {
        assert_eq!(format_utc(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00 UTC");
        assert_eq!(format_utc(1_797_475_197), "2026-12-17 02:39 UTC");
    }

    #[test]
    fn prices_neurons() {
        assert!((neurons_to_usd(1000.0) - 0.011).abs() < 1e-12);
        assert!(neurons_to_usd(0.0).abs() < f64::EPSILON);
    }
}
