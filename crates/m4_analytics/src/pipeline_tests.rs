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
            npk_pct: 50.0,
            npk_category: soil_contracts::reading::NutrientCategory::Ideal,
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
    assert!(result.trends.iter().any(|t| t.parameter == Parameter::Npk));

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
        .any(|s| s.contains("mean_npk_pct=")));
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
    assert!(result
        .provenance
        .inputs
        .iter()
        .any(|s| s.contains("sqi_score=")));
    assert!(result
        .provenance
        .inputs
        .iter()
        .any(|s| s.contains("sqi_category=")));
    assert!(result
        .provenance
        .inputs
        .iter()
        .any(|s| s.contains("forecast_12h_moisture_pct=")));
    assert!(result
        .provenance
        .inputs
        .iter()
        .any(|s| s.contains("forecast_12h_sqi=")));
}

#[test]
fn smooth_series_handles_short_input_without_panic() {
    let t0 = Utc::now();
    let short = vec![(t0, 50.0), (t0 + Duration::minutes(10), 52.0)];
    let smoothed = smooth_series(&short);
    assert_eq!(smoothed.len(), 2);
    assert_eq!(smoothed[0].1, 50.0);
}

#[test]
fn pipeline_is_deterministic_and_handles_unordered_timestamps() {
    let ordered = make_test_window(12);
    let mut reversed = ordered.readings.clone();
    reversed.reverse();
    let unordered = ReadingWindow {
        plot_id: ordered.plot_id,
        from: ordered.from,
        to: ordered.to,
        readings: reversed,
    };

    let first = process_soil_pipeline(&ordered).unwrap();
    let second = process_soil_pipeline(&ordered).unwrap();
    let from_unordered = process_soil_pipeline(&unordered).unwrap();

    assert_eq!(first.provenance.generated_at, ordered.to);
    assert_eq!(first, second);
    assert_eq!(first, from_unordered);
}

#[test]
fn suspect_readings_lower_pipeline_confidence() {
    let good_window = make_test_window(12);
    let suspect_readings = good_window
        .readings
        .iter()
        .map(|r| SoilReading {
            quality: QualityFlag::Suspect,
            ..*r
        })
        .collect();
    let suspect_window = ReadingWindow {
        plot_id: good_window.plot_id,
        from: good_window.from,
        to: good_window.to,
        readings: suspect_readings,
    };

    let good_res = process_soil_pipeline(&good_window).unwrap();
    let suspect_res = process_soil_pipeline(&suspect_window).unwrap();

    assert!(suspect_res.risks[0].confidence.value() < good_res.risks[0].confidence.value());
    assert!((suspect_res.risks[0].confidence.value() - 0.2).abs() < 1e-6);
}

#[test]
fn risks_follow_latest_smoothed_state_after_dry_to_waterlogged_transition() {
    use soil_contracts::{RiskKind, RiskLevel};

    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let t0 = Utc::now() - Duration::hours(6);
    // 40 sampel awal kering 0% (simulasi data historis sebelumnya),
    // lalu 10 sampel terakhir tergenang 100% (kondisi sensor aktual saat ini).
    let readings: Vec<SoilReading> = (0..50)
        .map(|i| SoilReading {
            device_id: dev,
            plot_id: plot,
            ts: t0 + Duration::minutes(5 * i as i64),
            moisture_pct: if i < 40 { 0.0 } else { 100.0 },
            temperature_c: 28.0,
            npk_pct: 50.0,
            npk_category: soil_contracts::reading::NutrientCategory::Ideal,
            ph: if i < 40 { 9.5 } else { 4.5 },
            ec_ms_cm: 0.5,
            quality: QualityFlag::Good,
        })
        .collect();
    let window = ReadingWindow {
        plot_id: plot,
        from: t0,
        to: t0 + Duration::minutes(5 * 50),
        readings,
    };

    let result = process_soil_pipeline(&window).unwrap();
    let wet = result
        .risks
        .iter()
        .find(|r| r.kind == RiskKind::Waterlogging)
        .unwrap();
    let dry = result
        .risks
        .iter()
        .find(|r| r.kind == RiskKind::Dryness)
        .unwrap();
    let ph_risk = result
        .risks
        .iter()
        .find(|r| r.kind == RiskKind::PhShift)
        .unwrap();

    assert_eq!(wet.level, RiskLevel::Critical);
    assert_eq!(dry.level, RiskLevel::Low);
    assert_eq!(ph_risk.level, RiskLevel::Low);
    assert!(result
        .provenance
        .inputs
        .iter()
        .any(|s| s == "risk_basis=latest_sma_3"));
    assert!(result
        .provenance
        .inputs
        .iter()
        .any(|s| s == "current_moisture_pct=100.00"));
}
