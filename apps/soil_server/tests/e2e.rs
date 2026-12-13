//! E2E-01: sensor -> M2/M1 -> M3 -> M4 -> M5, dengan M4 dan M5 dipasang lewat M6.

use chrono::{Duration, Utc};
use soil_contracts::{
    AlertLevel, ContractError, DeviceId, GrowthStage, PlantId, PlotId, Priority, RawReading, UserId,
};
use soil_server::App;

fn raw(device: DeviceId, ts: chrono::DateTime<Utc>, moisture: f32) -> RawReading {
    RawReading {
        device_id: device,
        ts,
        moisture_raw: moisture,
        temperature_raw: 27.0,
        npk_raw: 50.0,
        ph_raw: 4.0,
        ec_raw: 0.5,
    }
}

async fn feed(app: &App, device: DeviceId, moisture: f32, count: i64) -> chrono::DateTime<Utc> {
    let start = Utc::now() - Duration::minutes(count);
    for i in 0..count {
        app.ingest(raw(device, start + Duration::minutes(i), moisture))
            .await
            .unwrap();
    }
    start
}

#[tokio::test]
async fn waterlogged_plot_gets_drainage_recommendation_and_alert() {
    let (device, plot) = (DeviceId::new(), PlotId::new());
    let app = App::new(device, UserId::new(), plot).unwrap();
    let start = feed(&app, device, 93.0, 30).await;

    let (analysis, rec) = app
        .assess(
            &PlantId::new("nanas"),
            GrowthStage::Vegetative,
            start,
            Utc::now(),
        )
        .await
        .unwrap();

    assert_eq!(analysis.sample_count, 30);
    assert!(rec.action.contains("drainase"));
    assert!(rec.priority >= Priority::Normal);
    assert!(!rec.fired_rules.is_empty());
    assert_eq!(rec.provenance.source, "m5.basic_rules");
    assert_eq!(analysis.provenance.source, "m4.threshold_risk");

    let alerts = app.platform.alerts_for(&plot).unwrap();
    assert!(!alerts.is_empty());
    assert!(alerts.iter().any(|a| a.level >= AlertLevel::Warning));
}

#[tokio::test]
async fn healthy_plot_has_no_alert() {
    let (device, plot) = (DeviceId::new(), PlotId::new());
    let app = App::new(device, UserId::new(), plot).unwrap();
    let start = feed(&app, device, 60.0, 30).await;

    let (_, rec) = app
        .assess(
            &PlantId::new("nanas"),
            GrowthStage::Fruiting,
            start,
            Utc::now(),
        )
        .await
        .unwrap();

    assert_eq!(rec.priority, Priority::Low);
    assert!(app.platform.alerts_for(&plot).unwrap().is_empty());
}

#[tokio::test]
async fn unknown_device_is_rejected_end_to_end() {
    let (device, plot) = (DeviceId::new(), PlotId::new());
    let app = App::new(device, UserId::new(), plot).unwrap();

    let err = app
        .ingest(raw(DeviceId::new(), Utc::now(), 60.0))
        .await
        .unwrap_err();
    assert!(matches!(err, ContractError::Unauthorized));
}

#[tokio::test]
async fn disabling_the_analyzer_plugin_stops_assessment() {
    let (device, plot) = (DeviceId::new(), PlotId::new());
    let mut app = App::new(device, UserId::new(), plot).unwrap();
    let start = feed(&app, device, 60.0, 5).await;

    app.registry
        .set_enabled("m4.threshold_risk", false)
        .unwrap();
    let err = app
        .assess(
            &PlantId::new("nanas"),
            GrowthStage::Vegetative,
            start,
            Utc::now(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ContractError::Plugin(_)));
}

#[tokio::test]
async fn unified_web_server_has_zero_dummy_data_and_connects_m2_auth_to_m3() {
    use std::sync::Arc;

    use m2_gateway::m3_forwarder::M3Forwarder;
    use m3_platform::OrmPlatform;
    use soil_server::unified_server::build_unified_router;

    let platform = Arc::new(OrmPlatform::open_in_memory().await.unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let forwarder = M3Forwarder::from_base_url(&format!("http://{addr}"), None).ok();
    let (router, m2_state) = build_unified_router(platform.clone(), forwarder).await;

    // Pastikan database dimulai bersih: 1 perangkat fisik terdaftar (esp32-gambut-01), 0 pembacaan sensor dummy!
    let initial_devs = platform.list_devices().await.unwrap();
    assert_eq!(initial_devs.len(), 1);
    assert_eq!(
        initial_devs[0].external_id.as_deref(),
        Some("esp32-gambut-01")
    );
    let latest_initial = platform
        .latest_usable_for_device(&initial_devs[0].device_id)
        .await
        .unwrap();
    assert!(latest_initial.is_none());
    assert!(m2_state.snapshot.lock().unwrap().m3_sink_records.is_empty());

    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    // Kirim 1 snapshot ESP32 M1 ke server terpadu -> harus masuk ke M2 dan diteruskan ke OrmPlatform M3
    let snap_json = r#"{"type":"snapshot","cycle":1,"soil_moisture":{"status":"ok","raw":1410,"pct":65.0},"temperature":{"status":"ok","c":27.25},"npk":{"status":"ok","category_code":2,"category":"ideal","npk_pct":50.0},"ph":{"status":"ok","raw_12bit":1500,"adc_10bit":375,"value":4.0},"tds_ec":{"status":"ok","raw_12bit":900,"voltage":0.832,"ec_ms_cm":0.512,"tds_ppm":256.0,"temp_compensated":true}}"#;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert("x-device-id", "esp32-gambut-01".parse().unwrap());
    let resp = m2_gateway::http::post_m1_snapshot_handler(
        axum::extract::State(m2_state.clone()),
        headers,
        axum::Json(serde_json::from_str(snap_json).unwrap()),
    )
    .await;
    assert_eq!(resp.status(), axum::http::StatusCode::OK);

    let stored = platform
        .latest_usable_for_device(&initial_devs[0].device_id)
        .await
        .unwrap();
    assert!(stored.is_some());
    assert!((stored.unwrap().moisture_pct - 65.0).abs() < 1e-4);

    // Login sebagai admin_utama lewat handler RBAC M2 & tambah perangkat baru untuk petani_siti -> otomatis tersinkron ke OrmPlatform M3!
    let login_resp = axum::response::IntoResponse::into_response(
        m2_gateway::http_rbac::login_handler(
            axum::extract::State(m2_state.clone()),
            axum::Json(m2_gateway::http_rbac::LoginPayload {
                username: "admin_utama".to_string(),
                password: "admin123".to_string(),
            }),
        )
        .await,
    );
    assert_eq!(login_resp.status(), axum::http::StatusCode::OK);
    let login_bytes = axum::body::to_bytes(login_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let login_body: m2_gateway::http_rbac::LoginResponse =
        serde_json::from_slice(&login_bytes).unwrap();
    let token = login_body.token.unwrap();

    let mut admin_hdr = axum::http::HeaderMap::new();
    admin_hdr.insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let add_dev_resp = m2_gateway::http_rbac::register_device_handler(
        axum::extract::State(m2_state),
        admin_hdr,
        axum::Json(m2_gateway::http_rbac::RegisterDevicePayload {
            device_id: "esp32-gambut-02".to_string(),
            nama: "Alat Siti Blok B".to_string(),
            tipe: "ESP32 + Wi-Fi HTTP".to_string(),
            initial_interval_sec: Some(15),
            owner_username: "petani_siti".to_string(),
            plot_meta: m2_gateway::contracts::PlotMeta {
                plot_id: "PLOT-KALTENG-02".to_string(),
                name: "Lahan Siti Blok B".to_string(),
                latitude: -2.21,
                longitude: 113.92,
                area_ha: 1.4,
                plant: "padi".to_string(),
            },
        }),
    )
    .await;
    assert_eq!(add_dev_resp.status(), axum::http::StatusCode::CREATED);

    let after_devs = platform.list_devices().await.unwrap();
    assert_eq!(after_devs.len(), 2);
    assert!(after_devs
        .iter()
        .any(|d| d.external_id.as_deref() == Some("esp32-gambut-02")));
}
