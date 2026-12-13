use super::*;
use crate::contracts::{
    ec_us_cm_to_ms_cm, parse_m1_snapshot_json, NutrientCategory, PlotMeta, QualityFlag, RawReading,
};

fn sample_raw(moisture: f32, temp: f32, ph: f32, ec: f32) -> RawReading {
    RawReading {
        event_id: "evt-001".to_string(),
        device_id: "ESP32-GAMBUT-01".to_string(),
        ts: "2026-11-01T10:00:00Z".to_string(),
        timestamp_sec: 100,
        moisture_raw: moisture,
        temperature_raw: temp,
        npk_raw: 50.0,
        ph_raw: ph,
        ec_raw: ec,
    }
}

fn sample_plot() -> PlotMeta {
    PlotMeta {
        plot_id: "PLOT-KALIMANTAN-01".to_string(),
        name: "Petak Nanas Gambut Blok A".to_string(),
        latitude: -2.2083,
        longitude: 113.9167,
        area_ha: 1.5,
        plant: "nanas".to_string(),
    }
}

#[test]
fn test_all_peatland_sensors_normal() {
    let raw = sample_raw(68.5, 28.4, 4.5, 1.2);
    let anomalies = check_anomaly(&raw);
    assert!(anomalies.is_empty());
    assert_eq!(determine_quality(&raw), QualityFlag::Good);
    assert!(!should_trigger_buzzer(determine_quality(&raw)));
}

#[test]
fn test_warning_creates_suspect_quality() {
    let raw = sample_raw(15.0, 28.4, 4.5, 1.2);
    let anomalies = check_anomaly(&raw);
    assert_eq!(anomalies.len(), 1);
    assert_eq!(determine_quality(&raw), QualityFlag::Suspect);
    assert!(!should_trigger_buzzer(determine_quality(&raw)));
}

#[test]
fn test_critical_sensor_triggers_bad_quality_and_buzzer() {
    let raw = sample_raw(145.0, 28.4, -2.0, 1.2);
    let reading = validate_and_transform(&raw, &sample_plot()).unwrap();
    assert_eq!(reading.quality, QualityFlag::Bad);
    assert!(should_trigger_buzzer(reading.quality));
}

#[test]
fn test_interval_check_pure() {
    assert!(check_interval(300, 240, 60));
    assert!(!check_interval(280, 240, 60));
}

#[test]
fn test_classify_npk_aligned_with_m1() {
    assert_eq!(
        classify_npk(20.0),
        (NutrientCategory::TooLittle, SensorStatus::Warning)
    );
    assert_eq!(
        classify_npk(50.0),
        (NutrientCategory::Ideal, SensorStatus::Normal)
    );
    assert_eq!(
        classify_npk(80.0),
        (NutrientCategory::TooMuch, SensorStatus::Warning)
    );
    assert_eq!(
        classify_npk(-1.0),
        (NutrientCategory::TooLittle, SensorStatus::CriticalAnomaly)
    );
    assert_eq!(
        classify_npk(120.0),
        (NutrientCategory::TooLittle, SensorStatus::CriticalAnomaly)
    );
}

#[test]
fn test_ec_us_to_ms_conversion() {
    let converted = ec_us_cm_to_ms_cm(520.5);
    assert!((converted - 0.5205).abs() < 1e-5);
}

#[test]
fn test_parse_m1_snapshot_normal_and_null_error() {
    let valid_json = r#"{
        "type": "snapshot",
        "cycle": 1,
        "soil_moisture": {"status": "ok", "raw": 1200, "pct": 65.4},
        "temperature": {"status": "ok", "c": 27.5},
        "npk": {"status": "ok", "category_code": 2, "category": "ideal", "value": 45.0, "index": 145.0},
        "ph": {"status": "ok", "raw_12bit": 2000, "adc_10bit": 500, "value": 4.2},
        "tds_ec": {"status": "ok", "raw_12bit": 800, "voltage": 0.644, "ec_us_cm": 520.5, "tds_ppm": 260.2, "temp_compensated": true}
    }"#;
    let raw = parse_m1_snapshot_json(
        valid_json,
        "evt-m1-ok",
        "ESP32-GAMBUT-01",
        "2026-12-03T08:00:00Z",
        1000,
    )
    .unwrap();
    let reading = validate_and_transform(&raw, &sample_plot()).unwrap();
    assert_eq!(reading.quality, QualityFlag::Good);
    assert_eq!(reading.npk_category, NutrientCategory::Ideal);
    assert!((reading.ec_ms_cm - 0.5205).abs() < 1e-5);
    assert!(!should_trigger_buzzer(reading.quality));

    let fault_json = r#"{
        "type": "snapshot",
        "cycle": 2,
        "soil_moisture": {"status": "ok", "raw": 1200, "pct": 65.4},
        "temperature": {"status": "error", "c": null},
        "npk": {"status": "timeout", "category_code": null, "category": null, "value": null, "index": null},
        "ph": {"status": "out_of_range", "raw_12bit": 4095, "adc_10bit": 1023, "value": null},
        "tds_ec": {"status": "ok", "raw_12bit": 800, "voltage": 0.644, "ec_us_cm": 520.5, "tds_ppm": 260.2, "temp_compensated": true}
    }"#;
    let raw_fault = parse_m1_snapshot_json(
        fault_json,
        "evt-m1-fault",
        "ESP32-GAMBUT-01",
        "2026-12-03T08:01:00Z",
        1060,
    )
    .unwrap();
    let reading_fault = validate_and_transform(&raw_fault, &sample_plot()).unwrap();
    assert_eq!(reading_fault.quality, QualityFlag::Bad);
    assert!(should_trigger_buzzer(reading_fault.quality));
}

#[test]
fn test_parse_m1_refactored_snapshot_npk_pct_and_ec_ms_cm() {
    let m1_v2_json = r#"{
        "type": "snapshot",
        "cycle": 5,
        "soil_moisture": {"status": "ok", "raw": 1150, "pct": 66.2},
        "temperature": {"status": "ok", "c": 27.8},
        "npk": {"status": "ok", "category_code": 2, "category": "ideal", "npk_pct": 52.4},
        "ph": {"status": "ok", "raw_12bit": 2000, "adc_10bit": 500, "value": 4.5},
        "tds_ec": {"status": "ok", "raw_12bit": 820, "voltage": 0.660, "ec_ms_cm": 0.540, "tds_ppm": 270.0, "temp_compensated": true}
    }"#;
    let raw = parse_m1_snapshot_json(
        m1_v2_json,
        "evt-m1-v2-ok",
        "ESP32-GAMBUT-01",
        "2026-12-07T05:00:00Z",
        2000,
    )
    .unwrap();
    let reading = validate_and_transform(&raw, &sample_plot()).unwrap();
    assert_eq!(reading.quality, QualityFlag::Good);
    assert_eq!(reading.npk_category, NutrientCategory::Ideal);
    assert!((reading.npk_pct - 52.4).abs() < 1e-4);
    assert!((reading.ec_ms_cm - 0.540).abs() < 1e-4);
    assert!(!should_trigger_buzzer(reading.quality));

    let m1_v2_null_ec = r#"{
        "type": "snapshot",
        "cycle": 6,
        "soil_moisture": {"status": "error", "raw": 0, "pct": null},
        "temperature": {"status": "ok", "c": 27.8},
        "npk": {"status": "ok", "category_code": 2, "category": "ideal", "npk_pct": 52.4},
        "ph": {"status": "ok", "raw_12bit": 2000, "adc_10bit": 500, "value": 4.5},
        "tds_ec": {"status": "error", "raw_12bit": 0, "voltage": null, "ec_ms_cm": null, "tds_ppm": null, "temp_compensated": false}
    }"#;
    let raw_err = parse_m1_snapshot_json(
        m1_v2_null_ec,
        "evt-m1-v2-err",
        "ESP32-GAMBUT-01",
        "2026-12-07T05:01:00Z",
        2060,
    )
    .unwrap();
    let reading_err = validate_and_transform(&raw_err, &sample_plot()).unwrap();
    assert_eq!(reading_err.quality, QualityFlag::Bad);
    assert!(should_trigger_buzzer(reading_err.quality));
}
