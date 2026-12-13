use crate::aggregate::{sensor_health, Health};
use crate::plots::PlotMeta;
use chrono::{DateTime, Utc};
use serde::Serialize;
use soil_contracts::{Parameter, SoilReading};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParamSeries {
    pub moisture: Vec<Option<f32>>,
    pub temperature: Vec<Option<f32>>,
    pub npk: Vec<Option<f32>>,
    pub ph: Vec<Option<f32>>,
    pub ec: Vec<Option<f32>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlotOverview {
    pub plot: PlotMeta,
    pub latest: Option<SoilReading>,
    pub series: ParamSeries,
    pub health: Health,
}

#[derive(Debug, Clone, Copy)]
pub struct OverviewWindow {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub slots: usize,
    pub expected_secs: i64,
}

pub fn slot_means(
    points: &[(DateTime<Utc>, f32)],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    slots: usize,
) -> Vec<Option<f32>> {
    let n = slots.max(1);
    if to <= from {
        return vec![None; n];
    }

    let span_ms = (to - from).num_milliseconds().max(1);
    let totals = points
        .iter()
        .copied()
        .filter(|&(ts, value)| value.is_finite() && ts >= from && ts <= to)
        .fold(vec![(0.0_f64, 0_usize); n], |mut acc, (ts, value)| {
            let offset_ms = (ts - from).num_milliseconds();
            let idx = ((offset_ms as i128 * n as i128) / span_ms as i128) as usize;
            let slot = idx.min(n - 1);
            acc[slot].0 += value as f64;
            acc[slot].1 += 1;
            acc
        });

    totals
        .into_iter()
        .map(|(sum, count)| (count > 0).then(|| (sum / count as f64) as f32))
        .collect()
}

fn series_for(
    readings: &[SoilReading],
    parameter: Parameter,
    w: OverviewWindow,
) -> Vec<Option<f32>> {
    let points: Vec<(DateTime<Utc>, f32)> = readings
        .iter()
        .filter(|r| r.is_usable())
        .map(|r| (r.ts, r.value(parameter)))
        .collect();
    slot_means(&points, w.from, w.to, w.slots)
}

pub fn pick_latest(readings: &[SoilReading], fallback: Option<SoilReading>) -> Option<SoilReading> {
    readings
        .iter()
        .filter(|r| r.is_usable())
        .max_by_key(|r| r.ts)
        .cloned()
        .or_else(|| fallback.filter(|r| r.is_usable()))
}

pub fn build_plot_overview(
    meta: PlotMeta,
    readings: &[SoilReading],
    latest: Option<SoilReading>,
    w: OverviewWindow,
) -> PlotOverview {
    let series = ParamSeries {
        moisture: series_for(readings, Parameter::Moisture, w),
        temperature: series_for(readings, Parameter::Temperature, w),
        npk: series_for(readings, Parameter::Npk, w),
        ph: series_for(readings, Parameter::Ph, w),
        ec: series_for(readings, Parameter::Ec, w),
    };

    let health = if readings.is_empty() {
        sensor_health(latest.as_slice(), w.to, w.expected_secs)
    } else {
        sensor_health(readings, w.to, w.expected_secs)
    };

    PlotOverview {
        plot: meta,
        latest: pick_latest(readings, latest),
        series,
        health,
    }
}

#[cfg(test)]
#[path = "tests/overview.rs"]
mod tests;
