use super::*;
use chrono::TimeZone;
use soil_contracts::{DeviceId, PlotId, QualityFlag, SoilReading};

/// Setiap tuple = (kelembapan, pH, EC), satu sampel per 10 menit.
fn window(vals: &[(f32, f32, f32)]) -> ReadingWindow {
    let t0 = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let readings = vals
        .iter()
        .enumerate()
        .map(|(i, &(m, ph, ec))| SoilReading {
            device_id: dev,
            plot_id: plot,
            ts: t0 + Duration::minutes(10 * i as i64),
            moisture_pct: m,
            temperature_c: 27.0,
            npk_pct: 50.0,
            npk_category: soil_contracts::reading::NutrientCategory::Ideal,
            ph,
            ec_ms_cm: ec,
            quality: QualityFlag::Good,
        })
        .collect();
    ReadingWindow {
        plot_id: plot,
        from: t0,
        to: t0 + Duration::hours(2),
        readings,
    }
}

#[test]
fn physical_validation_rejects_impossible_values() {
    assert!(is_physically_valid(50.0, 4.0, 0.5));
    assert!(!is_physically_valid(101.0, 4.0, 0.5));
    assert!(!is_physically_valid(-1.0, 4.0, 0.5));
    assert!(!is_physically_valid(50.0, 15.0, 0.5));
    assert!(!is_physically_valid(50.0, 4.0, -0.1));
    assert!(!is_physically_valid(f32::NAN, 4.0, 0.5));
    assert!(!is_physically_valid(50.0, 4.0, f32::INFINITY));
}

#[test]
fn sustained_high_moisture_is_waterlogging() {
    let w = window(&[(90.0, 4.0, 0.5); 6]); // 50 menit
    assert_eq!(
        detect_waterlogging(&w, &WaterloggingConfig::default()).len(),
        1
    );
}

#[test]
fn short_moisture_spike_is_not_waterlogging() {
    let v: Vec<(f32, f32, f32)> = (0..6)
        .map(|i| {
            if i == 2 {
                (95.0, 4.0, 0.5)
            } else {
                (60.0, 4.0, 0.5)
            }
        })
        .collect();
    assert!(detect_waterlogging(&window(&v), &WaterloggingConfig::default()).is_empty());
}

#[test]
fn sudden_ph_drop_is_acid_shock() {
    let w = window(&[(60.0, 4.0, 0.5), (60.0, 4.0, 0.5), (60.0, 2.9, 0.5)]);
    let found = detect_acid_shock(&w, &AcidShockConfig::default());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parameter, Parameter::Ph);
}

#[test]
fn sudden_ph_rise_is_alkaline_shock() {
    let w = window(&[(60.0, 4.0, 0.5), (60.0, 4.1, 0.5), (60.0, 5.4, 0.5)]);
    let found = detect_alkaline_shock(&w, &AcidShockConfig::default());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parameter, Parameter::Ph);
    assert!(found[0].description.contains("Alkaline shock"));
    assert!(detect_anomalies(&w)
        .iter()
        .any(|a| a.parameter == Parameter::Ph && a.description.contains("Alkaline shock")));
}

#[test]
fn stable_ph_is_not_acid_shock() {
    let w = window(&[(60.0, 4.0, 0.5), (60.0, 3.9, 0.5), (60.0, 4.1, 0.5)]);
    assert!(detect_acid_shock(&w, &AcidShockConfig::default()).is_empty());
}

#[test]
fn high_ec_is_salinity_stress() {
    let w = window(&[(60.0, 4.0, 0.5), (60.0, 4.0, 3.0), (60.0, 4.0, 3.2)]);
    assert_eq!(
        detect_salinity_stress(&w, &SalinityConfig::default()).len(),
        1
    );
}

#[test]
fn single_ec_spike_is_not_salinity_stress() {
    let w = window(&[(60.0, 4.0, 0.5), (60.0, 4.0, 3.0), (60.0, 4.0, 0.5)]);
    assert!(detect_salinity_stress(&w, &SalinityConfig::default()).is_empty());
}
