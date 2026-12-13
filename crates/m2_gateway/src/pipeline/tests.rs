use super::*;
use crate::contracts::{NutrientCategory, QualityFlag};

#[test]
fn test_end_to_end_pure_pipeline_and_offline_reconnect() {
    let s0 = GatewaySnapshot::initial_seed();

    let raw1 = RawReading {
        event_id: "evt-100".to_string(),
        device_id: "esp32-gambut-01".to_string(),
        ts: "2026-11-01T10:00:00Z".to_string(),
        timestamp_sec: 1000,
        moisture_raw: 65.0,
        temperature_raw: 28.5,
        npk_raw: 50.0,
        ph_raw: 4.4,
        ec_raw: 1.1,
    };

    // 1. Kirim saat Online -> Masuk ke M3 Sink dengan Quality Good
    let (s1, out1) = process_sensor_event_pure(&s0, raw1);
    assert!(matches!(out1, PipelineOutcome::ForwardedToM3 { .. }));
    assert_eq!(s1.m3_sink_records.len(), 1);
    assert_eq!(s1.m3_sink_records[0].reading.quality, QualityFlag::Good);

    // 2. Matikan jaringan (Offline) -> Kirim data via MQTT -> Masuk ke Offline Buffer setelah 3x retry
    let s_offline = GatewaySnapshot {
        network_online: false,
        ..s1
    };
    let raw2 = RawReading {
        event_id: "evt-101".to_string(),
        device_id: "esp32-gambut-01".to_string(),
        ts: "2026-11-01T10:00:20Z".to_string(),
        timestamp_sec: 1020,
        moisture_raw: 62.0,
        temperature_raw: 29.0,
        npk_raw: 55.0,
        ph_raw: 4.3,
        ec_raw: 1.2,
    };
    let (s2, out2) = process_sensor_event_with_protocol_pure(&s_offline, raw2, "MQTT");
    assert!(matches!(out2, PipelineOutcome::BufferedOffline { .. }));
    assert_eq!(s2.offline_buffer.len(), 1);
    assert_eq!(s2.offline_buffer[0].failed_attempts, 3);
    assert_eq!(s2.m3_sink_records.len(), 1);

    // 3. Reconnect (Upload-on-Reconnect dengan fold murni) -> Buffer terkirim ke M3!
    let (s3, flush_outcomes) = flush_offline_buffer_pure(&s2);
    assert_eq!(flush_outcomes.len(), 1);
    assert!(s3.offline_buffer.is_empty());
    assert_eq!(s3.m3_sink_records.len(), 2);
}

#[test]
fn test_process_m1_snapshot_json_end_to_end() {
    let s0 = GatewaySnapshot::initial_seed();
    let m1_json = r#"{
        "type": "snapshot",
        "cycle": 1,
        "soil_moisture": {"status": "ok", "raw": 1200, "pct": 65.4},
        "temperature": {"status": "ok", "c": 27.5},
        "npk": {"status": "ok", "category_code": 2, "category": "ideal", "value": 45.0, "index": 145.0},
        "ph": {"status": "ok", "raw_12bit": 2000, "adc_10bit": 500, "value": 4.2},
        "tds_ec": {"status": "ok", "raw_12bit": 800, "voltage": 0.644, "ec_us_cm": 520.5, "tds_ppm": 260.2, "temp_compensated": true}
    }"#;

    let (s1, out) = process_m1_snapshot_pure(
        &s0,
        m1_json,
        "evt-m1-e2e",
        "esp32-gambut-01",
        "2026-12-03T08:00:00Z",
        1000,
        "MQTT",
    );

    match out {
        PipelineOutcome::ForwardedToM3 { envelope, .. } => {
            assert_eq!(envelope.reading.quality, QualityFlag::Good);
            assert_eq!(envelope.reading.npk_category, NutrientCategory::Ideal);
            assert!((envelope.reading.ec_ms_cm - 0.5205).abs() < 1e-5);
            assert!(!envelope.buzzer_alarm_active);
        }
        other => panic!("Seharusnya ForwardedToM3, dapat {:?}", other),
    }
    assert_eq!(s1.m3_sink_records.len(), 1);
}
