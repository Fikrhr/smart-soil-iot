//! Anggota 1: Pipeline orkestrasi fungsional monadik multi-parameter.

use chrono::{DateTime, Utc};
use soil_contracts::{AnalysisResult, Confidence, Parameter, Provenance, ReadingWindow, Trend};

use crate::analytics::{anomaly, statistics, trends};
use crate::error::{Result, SoilError};
use crate::{ID, VERSION};

/// Parameter tanah yang dianalisis dalam pipeline terpadu.
const MONITORED_PARAMETERS: [Parameter; 4] = [
    Parameter::Moisture,
    Parameter::Ph,
    Parameter::Ec,
    Parameter::Temperature,
];

/// Ukuran jendela perataan SMA untuk mereduksi jitter noise sensor.
const SMA_WINDOW: usize = 3;

/// Menghaluskan deret waktu sensor menggunakan closure SMA murni fungsional.
/// ponytail: SMA jendela 3 mereduksi noise sesaat; upgrade ke bobot adaptif saat frekuensi sensor dinamis.
fn smooth_series(series: &[(DateTime<Utc>, f32)]) -> Vec<(DateTime<Utc>, f32)> {
    if series.len() < SMA_WINDOW {
        return series.to_vec();
    }
    let raw_f64: Vec<f64> = series.iter().map(|(_, v)| f64::from(*v)).collect();
    let sma_calc = statistics::simple_moving_average(SMA_WINDOW);
    let smoothed = sma_calc(&raw_f64);

    series
        .iter()
        .zip(smoothed)
        .map(|(&(ts, raw), avg)| (ts, avg.map(|a| a as f32).unwrap_or(raw)))
        .collect()
}

/// Jalankan pipeline analitik fungsional secara monadik.
pub fn process_soil_pipeline(window: &ReadingWindow) -> Result<AnalysisResult> {
    let moisture = window.series(Parameter::Moisture);
    if moisture.is_empty() {
        return Err(SoilError::EmptyDataset);
    }

    let n = moisture.len() as f32;
    let confidence = Confidence::new(n / 30.0);

    let mut trends: Vec<Trend> = Vec::new();
    let mut inputs: Vec<String> = vec![
        format!("samples={}", moisture.len()),
        format!("aggregation=sma_{SMA_WINDOW}"),
    ];

    let mut mean_moisture = 0.0f32;

    for &param in &MONITORED_PARAMETERS {
        let raw = window.series(param);
        if raw.is_empty() {
            continue;
        }

        let smoothed = smooth_series(&raw);
        let vals_f64: Vec<f64> = smoothed.iter().map(|(_, v)| f64::from(*v)).collect();

        if let Some(avg) = statistics::mean(&vals_f64) {
            let avg_f32 = avg as f32;
            if param == Parameter::Moisture {
                mean_moisture = avg_f32;
            }
            let label = match param {
                Parameter::Moisture => "mean_moisture_pct",
                Parameter::Ph => "mean_ph",
                Parameter::Ec => "mean_ec_ms_cm",
                Parameter::Temperature => "mean_temperature_c",
            };
            inputs.push(format!("{label}={avg_f32:.2}"));
        }

        if let Some(t) = trends::evaluate_trend(param, &smoothed, confidence) {
            trends.push(t);
        }
    }

    let mean_of = |param: Parameter| -> Option<f32> {
        let smoothed = smooth_series(&window.series(param));
        let vals: Vec<f64> = smoothed.iter().map(|(_, v)| f64::from(*v)).collect();
        statistics::mean(&vals).map(|avg| avg as f32)
    };
    let mean_ph = mean_of(Parameter::Ph);
    let mean_ec = mean_of(Parameter::Ec);

    let risks = anomaly::evaluate_risks_full(
        &anomaly::RiskInputs {
            mean_moisture,
            mean_ph,
            mean_ec,
        },
        confidence,
    );
    let anomalies = anomaly::detect_anomalies(window);

    Ok(AnalysisResult {
        plot_id: window.plot_id,
        window_from: window.from,
        window_to: window.to,
        risks,
        anomalies,
        trends,
        sample_count: moisture.len(),
        provenance: Provenance {
            source: ID.into(),
            version: VERSION.into(),
            method: "functional_pipeline_m4".into(),
            inputs,
            generated_at: Utc::now(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use soil_contracts::{DeviceId, PlotId, QualityFlag, SoilReading};

    fn make_test_window(count: usize) -> ReadingWindow {
        let (dev, plot) = (DeviceId::new(), PlotId::new());
        let t0 = Utc::now();
        let readings = (0..count)
            .map(|i| SoilReading {
                device_id: dev,
                plot_id: plot,
                ts: t0 + Duration::minutes(10 * i as i64),
                moisture_pct: 60.0 + (i as f32 * 0.5),
                temperature_c: 27.0 + (i as f32 * 0.1),
                ph: 4.5 - (i as f32 * 0.02),
                ec_ms_cm: 0.5 + (i as f32 * 0.01),
                quality: QualityFlag::Good,
            })
            .collect();
        ReadingWindow {
            plot_id: plot,
            from: t0,
            to: t0 + Duration::minutes(10 * count as i64),
            readings,
        }
    }

    #[test]
    fn pipeline_rejects_empty_dataset() {
        let empty = ReadingWindow {
            plot_id: PlotId::new(),
            from: Utc::now(),
            to: Utc::now(),
            readings: vec![],
        };
        assert!(matches!(
            process_soil_pipeline(&empty),
            Err(SoilError::EmptyDataset)
        ));
    }

    #[test]
    fn pipeline_processes_all_parameters_and_smooths_trends() {
        let window = make_test_window(15);
        let result = process_soil_pipeline(&window).unwrap();

        assert_eq!(result.sample_count, 15);
        // Memastikan tren untuk parameter-parameter yang tersedia dihasilkan
        assert!(result
            .trends
            .iter()
            .any(|t| t.parameter == Parameter::Moisture));
        assert!(result.trends.iter().any(|t| t.parameter == Parameter::Ph));
        assert!(result.trends.iter().any(|t| t.parameter == Parameter::Ec));
        assert!(result
            .trends
            .iter()
            .any(|t| t.parameter == Parameter::Temperature));

        // Memastikan provenance mencakup metadata agregasi dan rata-rata tiap parameter
        assert!(result
            .provenance
            .inputs
            .iter()
            .any(|s| s.contains("aggregation=sma_3")));
        assert!(result
            .provenance
            .inputs
            .iter()
            .any(|s| s.contains("mean_ph=")));
        assert!(result
            .provenance
            .inputs
            .iter()
            .any(|s| s.contains("mean_ec_ms_cm=")));
    }

    #[test]
    fn smooth_series_handles_short_input_without_panic() {
        let t0 = Utc::now();
        let short = vec![(t0, 50.0), (t0 + Duration::minutes(10), 52.0)];
        let smoothed = smooth_series(&short);
        assert_eq!(smoothed.len(), 2);
        assert_eq!(smoothed[0].1, 50.0);
    }
}
