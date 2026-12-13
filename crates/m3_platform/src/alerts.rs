use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use soil_contracts::{Alert, AlertLevel, PlotId};
use std::collections::HashMap;

/// Batas atas jendela deduplikasi yang boleh diminta lewat API (7 hari).
const MAX_DEDUPE_SECS: i64 = 7 * 24 * 3600;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlertFilter {
    #[serde(alias = "plot")]
    pub plot_id: Option<PlotId>,
    #[serde(alias = "level")]
    pub min_level: Option<AlertLevel>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub dedupe_secs: Option<i64>,
}

fn sorted_desc(mut alerts: Vec<Alert>) -> Vec<Alert> {
    alerts.sort_by_key(|a| std::cmp::Reverse(a.ts));
    alerts
}

fn sorted_asc(alerts: &[Alert]) -> Vec<&Alert> {
    let mut items: Vec<&Alert> = alerts.iter().collect();
    items.sort_by_key(|a| a.ts);
    items
}

pub fn filter_alerts(alerts: &[Alert], f: &AlertFilter) -> Vec<Alert> {
    let matched = alerts
        .iter()
        .filter(|a| f.plot_id.is_none_or(|p| a.plot_id == p))
        .filter(|a| f.min_level.is_none_or(|l| a.level >= l))
        .filter(|a| f.from.is_none_or(|t| a.ts >= t))
        .filter(|a| f.to.is_none_or(|t| a.ts <= t))
        .cloned()
        .collect();
    sorted_desc(matched)
}

pub fn dedupe_alerts(alerts: &[Alert], cooldown: Duration) -> Vec<Alert> {
    let (_, kept) = sorted_asc(alerts).into_iter().fold(
        (
            HashMap::<(PlotId, String), DateTime<Utc>>::new(),
            Vec::new(),
        ),
        |(mut last_kept, mut out), a| {
            let key = (a.plot_id, format!("{:?}|{}", a.level, a.message));
            let should_keep = last_kept
                .get(&key)
                .is_none_or(|prev| a.ts - *prev >= cooldown);
            if should_keep {
                last_kept.insert(key, a.ts);
                out.push(a.clone());
            }
            (last_kept, out)
        },
    );
    kept
}

pub fn filter_and_dedupe(alerts: &[Alert], f: &AlertFilter) -> Vec<Alert> {
    let filtered = filter_alerts(alerts, f);
    match f.dedupe_secs.filter(|&s| s > 0) {
        None => filtered,
        Some(secs) => sorted_desc(dedupe_alerts(
            &filtered,
            Duration::seconds(secs.min(MAX_DEDUPE_SECS)),
        )),
    }
}

#[cfg(test)]
#[path = "tests/alerts.rs"]
mod tests;
