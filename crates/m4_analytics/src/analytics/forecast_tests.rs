use super::*;
use crate::analytics::sqi::SqiCategory;
use chrono::TimeZone;
use soil_contracts::reading::NutrientCategory;
use soil_contracts::{DeviceId, PlotId, QualityFlag, RiskLevel, SoilReading};

fn base_time() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 10, 0, 0, 0).unwrap()
}

fn make_reading(
    dev: DeviceId,
    plot: PlotId,
    ts: DateTime<Utc>,
    values: [f32; 4],
    quality: QualityFlag,
) -> SoilReading {
    SoilReading {
        device_id: dev,
        plot_id: plot,
        ts,
        moisture_pct: values[0],
        temperature_c: values[3],
        npk_pct: 50.0,
        npk_category: NutrientCategory::Ideal,
        ph: values[1],
        ec_ms_cm: values[2],
        quality,
    }
}

fn make_linear_window(
    count: usize,
    interval_min: i64,
    start: [f32; 3],
    per_hour: [f32; 3],
) -> ReadingWindow {
    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let t0 = base_time();
    let readings: Vec<SoilReading> = (0..count)
        .map(|i| {
            let hours = (i as f32 * interval_min as f32) / 60.0;
            make_reading(
                dev,
                plot,
                t0 + Duration::minutes(interval_min * i as i64),
                [
                    (start[0] + per_hour[0] * hours).clamp(0.0, 100.0),
                    (start[1] + per_hour[1] * hours).clamp(0.0, 14.0),
                    (start[2] + per_hour[2] * hours).max(0.0),
                    27.5,
                ],
                QualityFlag::Good,
            )
        })
        .collect();
    let to = readings.last().map(|r| r.ts).unwrap_or(t0);
    ReadingWindow {
        plot_id: plot,
        from: t0,
        to,
        readings,
    }
}

#[test]
fn rejects_empty_and_all_bad_datasets() {
    let plot = PlotId::new();
    let empty = ReadingWindow {
        plot_id: plot,
        from: base_time(),
        to: base_time(),
        readings: vec![],
    };
    assert!(matches!(
        forecast_soil(&empty),
        Err(SoilError::EmptyDataset)
    ));

    let dev = DeviceId::new();
    let all_bad = ReadingWindow {
        plot_id: plot,
        from: base_time(),
        to: base_time() + Duration::hours(2),
        readings: vec![
            make_reading(
                dev,
                plot,
                base_time(),
                [60.0, 4.5, 0.5, 27.0],
                QualityFlag::Bad,
            ),
            make_reading(
                dev,
                plot,
                base_time() + Duration::hours(1),
                [62.0, 4.5, 0.5, 27.0],
                QualityFlag::Calibrating,
            ),
        ],
    };
    assert!(matches!(
        forecast_soil(&all_bad),
        Err(SoilError::EmptyDataset)
    ));
}

#[test]
fn rejects_invalid_config_and_non_positive_horizons() {
    let w = make_linear_window(12, 30, [60.0, 4.5, 0.5], [0.5, 0.0, 0.0]);

    let bad_alpha = ForecastConfig {
        ema_alpha: 0.0,
        ..ForecastConfig::default()
    };
    assert!(matches!(
        forecast_soil_with(&w, &DEFAULT_HORIZONS_HOURS, &bad_alpha),
        Err(SoilError::ComputationError(_))
    ));

    let bad_half_life = ForecastConfig {
        half_life_hours: -5.0,
        ..ForecastConfig::default()
    };
    assert!(matches!(
        forecast_soil_with(&w, &DEFAULT_HORIZONS_HOURS, &bad_half_life),
        Err(SoilError::ComputationError(_))
    ));

    let bad_thresholds = ForecastConfig {
        moisture_dry_threshold_pct: 90.0,
        moisture_wet_threshold_pct: 80.0,
        ..ForecastConfig::default()
    };
    assert!(matches!(
        forecast_soil_with(&w, &DEFAULT_HORIZONS_HOURS, &bad_thresholds),
        Err(SoilError::ComputationError(_))
    ));

    assert!(matches!(
        forecast_soil_with(&w, &[3.0, 0.0], &ForecastConfig::default()),
        Err(SoilError::ComputationError(_))
    ));
    assert!(matches!(
        forecast_soil_with(&w, &[f32::NAN], &ForecastConfig::default()),
        Err(SoilError::ComputationError(_))
    ));
}

#[test]
fn single_sample_returns_empty_horizons_without_panic() {
    let w = make_linear_window(1, 30, [65.0, 4.5, 0.5], [0.0, 0.0, 0.0]);
    let report = forecast_soil(&w).expect("satu sampel tidak boleh panic");
    assert_eq!(report.sample_count, 1);
    assert!(report.horizons.is_empty());
    assert!(report.threshold_etas.is_empty());
}

#[test]
fn forecasts_multi_horizon_weather_style_cards_with_sqi_and_risks() {
    // Kelembapan naik dari 62% menuju 74% dalam 6 jam (+2%/jam), pH & EC ideal
    let w = make_linear_window(13, 30, [62.0, 4.5, 0.5], [2.0, 0.0, 0.0]);
    let report = forecast_soil(&w).expect("prakiraan harus berhasil");

    assert_eq!(report.horizons.len(), 4);
    assert_eq!(report.horizons[0].horizon_hours, 3.0);
    assert_eq!(report.horizons[3].horizon_hours, 24.0);

    let moisture_at = |idx: usize| {
        report.horizons[idx]
            .parameters
            .iter()
            .find(|p| p.parameter == Parameter::Moisture)
            .expect("kelembapan harus ada")
            .predicted_value
    };

    // Nilai proyeksi meningkat seiring horizon
    assert!(moisture_at(0) < moisture_at(1));
    assert!(moisture_at(1) < moisture_at(2));
    assert!(moisture_at(2) <= moisture_at(3));

    // Pada +3j masih sekitar ~78-80% (Good/Excellent), pada +24j sudah jenuh (100%, Waterlogging Critical)
    let sqi_3h = report.horizons[0].predicted_sqi.expect("SQI +3j harus ada");
    let sqi_24h = report.horizons[3]
        .predicted_sqi
        .expect("SQI +24j harus ada");
    assert!(sqi_24h.score < sqi_3h.score);
    assert!(sqi_24h.category <= SqiCategory::Good);

    let dom_24h = report.horizons[3]
        .dominant_risk
        .as_ref()
        .expect("risiko dominan +24j harus ada");
    assert_eq!(dom_24h.kind, RiskKind::Waterlogging);
    assert_eq!(dom_24h.level, RiskLevel::Critical);
}

#[test]
fn clamps_extreme_projections_to_physical_bounds() {
    // Laju naik kelembapan ekstrem (+10%/jam), pH turun tajam (-1.5/jam), EC turun (-1.0/jam)
    let w = make_linear_window(6, 30, [70.0, 5.0, 2.5], [10.0, -1.5, -1.0]);
    let report = forecast_soil(&w).expect("nilai ekstrem tetap diproses");

    for h in &report.horizons {
        for pf in &h.parameters {
            match pf.parameter {
                Parameter::Moisture | Parameter::Npk => {
                    assert!((0.0..=100.0).contains(&pf.predicted_value));
                    assert!((0.0..=100.0).contains(&pf.lower_bound));
                    assert!((0.0..=100.0).contains(&pf.upper_bound));
                }
                Parameter::Ph => {
                    assert!((0.0..=14.0).contains(&pf.predicted_value));
                    assert!((0.0..=14.0).contains(&pf.lower_bound));
                    assert!((0.0..=14.0).contains(&pf.upper_bound));
                }
                Parameter::Ec => {
                    assert!(pf.predicted_value >= 0.0);
                    assert!(pf.lower_bound >= 0.0);
                    assert!(pf.upper_bound >= 0.0);
                }
                Parameter::Temperature => {
                    assert!((-10.0..=70.0).contains(&pf.predicted_value));
                }
            }
            assert!(pf.lower_bound <= pf.predicted_value);
            assert!(pf.predicted_value <= pf.upper_bound);
        }
    }

    let ph_24h = report.horizons[3]
        .parameters
        .iter()
        .find(|p| p.parameter == Parameter::Ph)
        .unwrap();
    assert_eq!(ph_24h.predicted_value, 0.0);

    let moisture_24h = report.horizons[3]
        .parameters
        .iter()
        .find(|p| p.parameter == Parameter::Moisture)
        .unwrap();
    assert_eq!(moisture_24h.predicted_value, 100.0);
}

#[test]
fn confidence_decays_monotonically_with_horizon_and_bounds_widen_with_noise() {
    let clean = make_linear_window(36, 15, [60.0, 4.5, 0.5], [0.5, 0.0, 0.0]);
    let clean_report = forecast_soil(&clean).unwrap();

    let confs: Vec<f32> = clean_report
        .horizons
        .iter()
        .map(|h| h.confidence.value())
        .collect();
    assert!(confs[0] > confs[1]);
    assert!(confs[1] > confs[2]);
    assert!(confs[2] > confs[3]);
    assert!((confs[3] - 0.5).abs() < 1e-3);

    // Buat jendela ber-noise dengan laju rata-rata sama (+0.5%/jam)
    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let t0 = base_time();
    let noisy_readings: Vec<SoilReading> = (0..36)
        .map(|i| {
            let hours = (i as f32 * 15.0) / 60.0;
            let jitter = if i % 2 == 0 { 4.0 } else { -4.0 };
            make_reading(
                dev,
                plot,
                t0 + Duration::minutes(15 * i as i64),
                [60.0 + 0.5 * hours + jitter, 4.5, 0.5, 27.5],
                QualityFlag::Good,
            )
        })
        .collect();
    let noisy = ReadingWindow {
        plot_id: plot,
        from: t0,
        to: noisy_readings.last().unwrap().ts,
        readings: noisy_readings,
    };
    let noisy_report = forecast_soil(&noisy).unwrap();

    let span = |rep: &SoilForecastReport, idx: usize| {
        let pf = rep.horizons[idx]
            .parameters
            .iter()
            .find(|p| p.parameter == Parameter::Moisture)
            .unwrap();
        pf.upper_bound - pf.lower_bound
    };

    assert!(span(&noisy_report, 1) > span(&clean_report, 1));
    assert!(span(&noisy_report, 2) > span(&noisy_report, 0));
}

#[test]
fn estimates_time_to_threshold_for_waterlogging_and_dryness() {
    // 1. Menuju genangan (85%): naik +1%/jam berakhir sekitar 79%
    let wetting = make_linear_window(13, 30, [73.0, 4.5, 0.5], [1.0, 0.0, 0.0]);
    let wet_rep = forecast_soil(&wetting).unwrap();
    let wet_eta = wet_rep
        .threshold_etas
        .iter()
        .find(|e| e.kind == RiskKind::Waterlogging)
        .expect("harus ada ETA genangan");
    assert!(wet_eta.estimated_hours > 0.0 && wet_eta.estimated_hours < 12.0);
    assert!(wet_rep
        .threshold_etas
        .iter()
        .all(|e| e.kind != RiskKind::Dryness));

    // 2. Menuju kekeringan (45%): turun -2%/jam berakhir sekitar 55%
    let drying = make_linear_window(11, 30, [65.0, 4.5, 0.5], [-2.0, 0.0, 0.0]);
    let dry_rep = forecast_soil(&drying).unwrap();
    let dry_eta = dry_rep
        .threshold_etas
        .iter()
        .find(|e| e.kind == RiskKind::Dryness)
        .expect("harus ada ETA kekeringan");
    assert!(dry_eta.estimated_hours > 0.0 && dry_eta.estimated_hours < 10.0);

    // 3. Sudah melewati ambang genangan (>= 85%) -> ETA = 0.0
    let already_wet = make_linear_window(10, 30, [88.0, 4.5, 0.5], [0.0, 0.0, 0.0]);
    let already_wet_rep = forecast_soil(&already_wet).unwrap();
    let zero_eta = already_wet_rep
        .threshold_etas
        .iter()
        .find(|e| e.kind == RiskKind::Waterlogging)
        .expect("sudah genangan harus melapor ETA 0 jam");
    assert_eq!(zero_eta.estimated_hours, 0.0);

    // 4. Stabil di zona aman (60%) -> tidak ada ETA ambang bahaya
    let stable = make_linear_window(10, 30, [60.0, 4.5, 0.5], [0.0, 0.0, 0.0]);
    let stable_rep = forecast_soil(&stable).unwrap();
    assert!(stable_rep.threshold_etas.is_empty());
}

#[test]
fn input_window_is_not_mutated_and_unordered_timestamps_are_handled() {
    let ordered = make_linear_window(10, 30, [58.0, 4.4, 0.6], [1.2, -0.02, 0.01]);
    let mut reversed_readings = ordered.readings.clone();
    reversed_readings.reverse();
    let unordered = ReadingWindow {
        plot_id: ordered.plot_id,
        from: ordered.from,
        to: ordered.to,
        readings: reversed_readings,
    };
    let snapshot = unordered.clone();

    let rep_ordered = forecast_soil(&ordered).unwrap();
    let rep_unordered = forecast_soil(&unordered).unwrap();

    // Input tidak bermutasi dan hasil tetap identik walau urutan timestamp dibalik
    assert_eq!(unordered, snapshot);
    assert_eq!(rep_ordered, rep_unordered);
}

#[test]
fn forecast_includes_npk_parameter() {
    let w = make_linear_window(10, 30, [58.0, 4.5, 0.5], [0.2, 0.0, 0.0]);
    let rep = forecast_soil(&w).unwrap();
    assert!(rep
        .horizons
        .iter()
        .all(|h| h.parameters.iter().any(|p| p.parameter == Parameter::Npk)));
}
