//! Independent analytics plugin for the Smart Soil platform.
//!
//! Built outside the platform repository and installed as a prebuilt library. It reports two
//! risks the other plugins do not cover:
//! - [`RiskKind::EcAnomaly`] from mean electrical conductivity (salinity).
//! - [`RiskKind::PhShift`] from how far mean pH drifts outside the 4.0-6.5 peat range.
//!
//! Single readings whose EC deviates more than three standard deviations from the mean are
//! reported as anomalies.

use async_trait::async_trait;
use chrono::Utc;
use soil_contracts::{
    AnalysisResult, Analyzer, Anomaly, Confidence, ContractError, Parameter, PluginKind,
    PluginMeta, Provenance, ReadingWindow, Result, RiskKind, RiskLevel, RiskScore,
};

const ID: &str = "ext.ec_salinity";
const VERSION: &str = "0.1.0";
const EC_SAFE_MS_CM: f64 = 1.0;
const EC_CRITICAL_MS_CM: f64 = 3.0;
const PH_LOW: f64 = 4.0;
const PH_HIGH: f64 = 6.5;
const PH_CRITICAL_DRIFT: f64 = 1.5;
const ANOMALY_SIGMAS: f64 = 3.0;

/// Salinity and pH analyzer.
#[derive(Debug, Default)]
pub struct SalinityAnalyzer;

fn mean_and_std(values: &[f64]) -> (f64, f64) {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    (mean, variance.sqrt())
}

fn level(score: f32) -> RiskLevel {
    match score {
        s if s >= 0.85 => RiskLevel::Critical,
        s if s >= 0.6 => RiskLevel::High,
        s if s >= 0.3 => RiskLevel::Medium,
        _ => RiskLevel::Low,
    }
}

fn risk(kind: RiskKind, score: f64, confidence: Confidence) -> RiskScore {
    let score = score.clamp(0.0, 1.0) as f32;
    RiskScore {
        kind,
        score,
        level: level(score),
        confidence,
    }
}

/// Salinity score: 0 at or below the safe EC, 1 at the critical EC.
pub fn salinity_score(mean_ec: f64) -> f64 {
    (mean_ec - EC_SAFE_MS_CM) / (EC_CRITICAL_MS_CM - EC_SAFE_MS_CM)
}

/// pH drift score: 0 inside the peat range, 1 at the critical drift outside it.
pub fn ph_drift_score(mean_ph: f64) -> f64 {
    let drift = if mean_ph < PH_LOW {
        PH_LOW - mean_ph
    } else if mean_ph > PH_HIGH {
        mean_ph - PH_HIGH
    } else {
        0.0
    };
    drift / PH_CRITICAL_DRIFT
}

#[async_trait]
impl Analyzer for SalinityAnalyzer {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: ID.into(),
            name: "Salinity and pH analyzer".into(),
            version: VERSION.into(),
            kind: PluginKind::Analytics,
            description:
                "Independent plugin: flags soil salinity from EC and pH drift away from the peat range"
                    .into(),
            requires_contracts_major: 0,
        }
    }

    async fn analyze(&self, window: &ReadingWindow) -> Result<AnalysisResult> {
        let ec_series = window.series(Parameter::Ec);
        if ec_series.is_empty() {
            return Err(ContractError::Validation(
                "no usable readings in window".into(),
            ));
        }
        let ec: Vec<f64> = ec_series.iter().map(|(_, v)| f64::from(*v)).collect();
        let ph: Vec<f64> = window
            .series(Parameter::Ph)
            .iter()
            .map(|(_, v)| f64::from(*v))
            .collect();
        let (mean_ec, std_ec) = mean_and_std(&ec);
        let (mean_ph, _) = mean_and_std(&ph);
        let confidence = Confidence::new((ec.len() as f32 / 30.0).min(1.0));

        let anomalies = ec_series
            .iter()
            .filter(|(_, v)| {
                std_ec > 0.0 && (f64::from(*v) - mean_ec).abs() > ANOMALY_SIGMAS * std_ec
            })
            .map(|(ts, v)| Anomaly {
                ts: *ts,
                parameter: Parameter::Ec,
                description: format!("EC {v:.2} mS/cm deviates from mean {mean_ec:.2}"),
                severity: RiskLevel::Medium,
            })
            .collect();

        Ok(AnalysisResult {
            plot_id: window.plot_id,
            window_from: window.from,
            window_to: window.to,
            risks: vec![
                risk(RiskKind::EcAnomaly, salinity_score(mean_ec), confidence),
                risk(RiskKind::PhShift, ph_drift_score(mean_ph), confidence),
            ],
            anomalies,
            trends: vec![],
            sample_count: ec.len(),
            provenance: Provenance {
                source: ID.into(),
                version: VERSION.into(),
                method: "mean_threshold_salinity_ph".into(),
                inputs: vec![
                    format!("samples={}", ec.len()),
                    format!("mean_ec_ms_cm={mean_ec:.3}"),
                    format!("mean_ph={mean_ph:.2}"),
                ],
                generated_at: Utc::now(),
            },
        })
    }
}

m6_plugin::export_plugin!(analyzer, SalinityAnalyzer);

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use m6_plugin::sdk::block_on;
    use soil_contracts::{DeviceId, PlotId, QualityFlag, SoilReading};

    fn window(ec: f32, ph: f32) -> ReadingWindow {
        let plot = PlotId::new();
        let start = Utc::now();
        ReadingWindow {
            plot_id: plot,
            from: start,
            to: start + Duration::minutes(30),
            readings: (0..30)
                .map(|i| SoilReading {
                    device_id: DeviceId::new(),
                    plot_id: plot,
                    ts: start + Duration::minutes(i),
                    moisture_pct: 60.0,
                    temperature_c: 27.0,
                    ph,
                    ec_ms_cm: ec,
                    quality: QualityFlag::Good,
                })
                .collect(),
        }
    }

    fn level_of(result: &AnalysisResult, kind: RiskKind) -> RiskLevel {
        result.risks.iter().find(|r| r.kind == kind).unwrap().level
    }

    #[test]
    fn healthy_peat_is_low_risk() {
        let result = block_on(SalinityAnalyzer.analyze(&window(0.5, 4.5))).unwrap();
        assert_eq!(level_of(&result, RiskKind::EcAnomaly), RiskLevel::Low);
        assert_eq!(level_of(&result, RiskKind::PhShift), RiskLevel::Low);
    }

    #[test]
    fn saline_and_very_acidic_soil_is_flagged() {
        let result = block_on(SalinityAnalyzer.analyze(&window(3.2, 2.6))).unwrap();
        assert_eq!(level_of(&result, RiskKind::EcAnomaly), RiskLevel::Critical);
        assert!(level_of(&result, RiskKind::PhShift) >= RiskLevel::High);
    }

    #[test]
    fn ec_spike_is_an_anomaly() {
        let mut w = window(0.5, 5.0);
        w.readings[10].ec_ms_cm = 4.0;
        let result = block_on(SalinityAnalyzer.analyze(&w)).unwrap();
        assert_eq!(result.anomalies.len(), 1);
    }

    #[test]
    fn empty_window_is_rejected() {
        let mut w = window(0.5, 5.0);
        w.readings.clear();
        assert!(block_on(SalinityAnalyzer.analyze(&w)).is_err());
    }
}
