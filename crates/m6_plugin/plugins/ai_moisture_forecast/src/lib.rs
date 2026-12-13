//! Demonstration AI model plugin: fits a least-squares line to soil moisture and forecasts it
//! 24 hours ahead, turning the forecast into dryness and waterlogging risks.
//!
//! The projected change is scaled by the fit's r-squared, so a noisy series forecasts close to
//! its current level instead of extrapolating noise.

use async_trait::async_trait;
use chrono::Utc;
use soil_contracts::{
    AnalysisResult, Analyzer, Confidence, ContractError, Parameter, PluginKind, PluginMeta,
    Provenance, ReadingWindow, Result, RiskKind, RiskLevel, RiskScore, Trend, TrendDirection,
};

const ID: &str = "m6.ai_moisture_forecast";
const VERSION: &str = "0.1.0";
const HORIZON_HOURS: f64 = 24.0;

/// Linear moisture forecast model.
#[derive(Debug, Default)]
pub struct MoistureForecast;

struct Fit {
    slope_per_hour: f64,
    forecast: f64,
    r_squared: f64,
}

fn fit(series: &[(f64, f64)]) -> Option<Fit> {
    let n = series.len() as f64;
    if series.len() < 2 {
        return None;
    }
    let mean_x = series.iter().map(|p| p.0).sum::<f64>() / n;
    let mean_y = series.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = series.iter().map(|p| (p.0 - mean_x).powi(2)).sum();
    let sxy: f64 = series.iter().map(|p| (p.0 - mean_x) * (p.1 - mean_y)).sum();
    let syy: f64 = series.iter().map(|p| (p.1 - mean_y).powi(2)).sum();
    if sxx == 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let intercept = mean_y - slope * mean_x;
    let last_x = series.last()?.0;
    let r_squared = if syy == 0.0 {
        1.0
    } else {
        (sxy * sxy) / (sxx * syy)
    };
    let current = intercept + slope * last_x;
    let damped_change = slope * HORIZON_HOURS * r_squared;
    Some(Fit {
        slope_per_hour: slope,
        forecast: (current + damped_change).clamp(0.0, 100.0),
        r_squared,
    })
}

fn risk(kind: RiskKind, score: f64, confidence: Confidence) -> RiskScore {
    let score = score.clamp(0.0, 1.0) as f32;
    let level = match score {
        s if s >= 0.85 => RiskLevel::Critical,
        s if s >= 0.6 => RiskLevel::High,
        s if s >= 0.3 => RiskLevel::Medium,
        _ => RiskLevel::Low,
    };
    RiskScore {
        kind,
        score,
        level,
        confidence,
    }
}

#[async_trait]
impl Analyzer for MoistureForecast {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: ID.into(),
            name: "Moisture forecast model".into(),
            version: VERSION.into(),
            kind: PluginKind::AiModel,
            description: "Least-squares model that forecasts soil moisture 24 hours ahead".into(),
            requires_contracts_major: 0,
        }
    }

    async fn analyze(&self, window: &ReadingWindow) -> Result<AnalysisResult> {
        let raw = window.series(Parameter::Moisture);
        let start = raw
            .first()
            .map(|p| p.0)
            .ok_or_else(|| ContractError::Validation("no usable moisture readings".into()))?;
        let series: Vec<(f64, f64)> = raw
            .iter()
            .map(|(ts, v)| ((*ts - start).num_seconds() as f64 / 3600.0, f64::from(*v)))
            .collect();
        let model = fit(&series).ok_or_else(|| {
            ContractError::Validation("need at least two readings at different times".into())
        })?;

        let sample_factor = (series.len() as f64 / 30.0).min(1.0);
        let confidence = Confidence::new((model.r_squared.max(0.3) * sample_factor) as f32);
        let dryness = (40.0 - model.forecast) / 25.0;
        let waterlogging = (model.forecast - 75.0) / 20.0;
        let direction = match model.slope_per_hour {
            s if s > 0.05 => TrendDirection::Rising,
            s if s < -0.05 => TrendDirection::Falling,
            _ => TrendDirection::Stable,
        };

        Ok(AnalysisResult {
            plot_id: window.plot_id,
            window_from: window.from,
            window_to: window.to,
            risks: vec![
                risk(RiskKind::Dryness, dryness, confidence),
                risk(RiskKind::Waterlogging, waterlogging, confidence),
            ],
            anomalies: vec![],
            trends: vec![Trend {
                parameter: Parameter::Moisture,
                direction,
                slope_per_hour: model.slope_per_hour as f32,
                confidence,
            }],
            sample_count: series.len(),
            provenance: Provenance {
                source: ID.into(),
                version: VERSION.into(),
                method: "least_squares_forecast".into(),
                inputs: vec![
                    format!("samples={}", series.len()),
                    format!("forecast_24h_pct={:.1}", model.forecast),
                    format!("r_squared={:.3}", model.r_squared),
                ],
                generated_at: Utc::now(),
            },
        })
    }
}

m6_plugin::export_plugin!(analyzer, MoistureForecast);
