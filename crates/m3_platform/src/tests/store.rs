use super::*;
use chrono::Duration;

fn reading(plot: PlotId, ts: DateTime<Utc>) -> SoilReading {
    SoilReading {
        device_id: DeviceId::new(),
        plot_id: plot,
        ts,
        moisture_pct: 60.0,
        temperature_c: 27.0,
        npk_pct: 52.0,
        npk_category: NutrientCategory::Ideal,
        ph: 4.0,
        ec_ms_cm: 0.5,
        quality: QualityFlag::Good,
    }
}

#[tokio::test]
async fn ingest_then_query_window() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    let t0 = Utc::now();
    for i in 0..6 {
        p.ingest(reading(plot, t0 + Duration::minutes(i)))
            .await
            .unwrap();
    }
    p.ingest(reading(PlotId::new(), t0)).await.unwrap();

    let w = p
        .window(&plot, t0, t0 + Duration::minutes(2))
        .await
        .unwrap();
    assert_eq!(w.readings.len(), 3);
    let latest = p.latest(&plot).await.unwrap().unwrap();
    assert_eq!(
        latest.ts.timestamp_millis(),
        (t0 + Duration::minutes(5)).timestamp_millis()
    );
}

#[tokio::test]
async fn duplicate_reading_is_not_stored_twice() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    let r = reading(plot, Utc::now() - Duration::minutes(1));
    assert!(p.ingest_checked(r.clone()).unwrap());
    assert!(!p.ingest_checked(r.clone()).unwrap());
    // lewat trait pun tidak error dan tidak menggandakan data
    p.ingest(r).await.unwrap();
    let w = p
        .window(&plot, Utc::now() - Duration::hours(1), Utc::now())
        .await
        .unwrap();
    assert_eq!(w.readings.len(), 1);
}

#[test]
fn invalid_readings_are_rejected_before_storage() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();

    let mut nan = reading(plot, Utc::now());
    nan.ph = f32::NAN;
    assert!(matches!(
        p.ingest_checked(nan),
        Err(ContractError::Validation(_))
    ));

    let future = reading(plot, Utc::now() + Duration::days(365));
    assert!(matches!(
        p.ingest_checked(future),
        Err(ContractError::Validation(_))
    ));
}

#[tokio::test]
async fn empty_platform_returns_empty_results() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    assert!(p.latest(&plot).await.unwrap().is_none());
    let w = p
        .window(&plot, Utc::now() - Duration::hours(1), Utc::now())
        .await
        .unwrap();
    assert!(w.readings.is_empty());
    assert!(p.list_plots().unwrap().is_empty());
    assert!(p.all_alerts().unwrap().is_empty());
}

#[tokio::test]
async fn window_is_sorted_and_bounds_are_inclusive() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    let t0 = Utc::now() - Duration::hours(1);
    for i in [3, 1, 2, 0] {
        p.ingest(reading(plot, t0 + Duration::minutes(i)))
            .await
            .unwrap();
    }
    let w = p
        .window(&plot, t0, t0 + Duration::minutes(3))
        .await
        .unwrap();
    let stamps: Vec<_> = w.readings.iter().map(|r| r.ts).collect();
    let mut sorted = stamps.clone();
    sorted.sort();
    assert_eq!(stamps, sorted);
    assert_eq!(stamps.len(), 4);
}

#[test]
fn plots_are_listed_by_name() {
    use crate::plots::NewPlot;
    let p = SqlitePlatform::open_in_memory().unwrap();
    for name in ["Petak B", "Petak A"] {
        let meta = PlotMeta::from_new(NewPlot {
            name: name.into(),
            area_ha: None,
            plant: None,
        })
        .unwrap();
        p.register_plot(meta).unwrap();
    }
    let names: Vec<String> = p
        .list_plots()
        .unwrap()
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(names, vec!["Petak A", "Petak B"]);
}

#[tokio::test]
async fn alerts_are_stored() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    p.raise(Alert {
        plot_id: plot,
        ts: Utc::now(),
        level: AlertLevel::Warning,
        message: "uji".into(),
        provenance: Provenance {
            source: "test".into(),
            version: "0".into(),
            method: "manual".into(),
            inputs: vec![],
            generated_at: Utc::now(),
        },
    })
    .await
    .unwrap();
    assert_eq!(p.alerts_for(&plot).unwrap().len(), 1);
    assert!(p.alerts_for(&PlotId::new()).unwrap().is_empty());
}

fn alert(plot: PlotId, message: &str) -> Alert {
    Alert {
        plot_id: plot,
        ts: Utc::now(),
        level: AlertLevel::Info,
        message: message.into(),
        provenance: Provenance {
            source: "test".into(),
            version: "0".into(),
            method: "manual".into(),
            inputs: vec![],
            generated_at: Utc::now(),
        },
    }
}

#[tokio::test]
async fn latest_usable_skips_newer_bad_reading() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    let t0 = Utc::now() - Duration::hours(1);
    p.ingest_checked(reading(plot, t0)).unwrap();
    let mut bad = reading(plot, t0 + Duration::minutes(5));
    bad.quality = QualityFlag::Bad;
    p.ingest_checked(bad).unwrap();

    let usable = p.latest_usable(&plot).unwrap().unwrap();
    assert_eq!(usable.ts.timestamp_millis(), t0.timestamp_millis());
    let raw = p.latest(&plot).await.unwrap().unwrap();
    assert_eq!(
        raw.ts.timestamp_millis(),
        (t0 + Duration::minutes(5)).timestamp_millis()
    );
}

#[tokio::test]
async fn blank_or_overlong_alert_messages_are_rejected() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    for bad in ["", "   ", &"x".repeat(501)] {
        assert!(matches!(
            p.raise(alert(plot, bad)).await,
            Err(ContractError::Validation(_))
        ));
    }
    p.raise(alert(plot, &"x".repeat(500))).await.unwrap();
    assert_eq!(p.all_alerts().unwrap().len(), 1);
}

fn new_device(name: &str, external: Option<&str>) -> crate::devices::NewDevice {
    crate::devices::NewDevice {
        external_id: external.map(str::to_string),
        name: name.into(),
        region: Some("Samarinda".into()),
        plot_id: None,
        plant: None,
    }
}

fn temp_db_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("soil_m3_{}.db", uuid::Uuid::new_v4()))
}

#[tokio::test]
async fn data_survives_reopening_the_database_file() {
    let path = temp_db_path();
    let plot = PlotId::new();
    let device = crate::devices::DeviceMeta::from_new(new_device("Node A", Some("ESP-A"))).unwrap();
    let device_id = device.device_id;
    let ts = Utc::now() - Duration::minutes(5);
    {
        let p = SqlitePlatform::open(&path).unwrap();
        let mut r = reading(plot, ts);
        r.device_id = device_id;
        assert!(p.ingest_checked(r).unwrap());
        p.register_device(device).unwrap();
        p.raise(alert(plot, "tersimpan")).await.unwrap();
    }
    let p = SqlitePlatform::open(&path).unwrap();
    let rows = p
        .window_for_device(&device_id, ts - Duration::hours(1), Utc::now())
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].ts.timestamp_millis(), ts.timestamp_millis());
    assert_eq!(p.list_devices().unwrap().len(), 1);
    assert_eq!(p.all_alerts().unwrap()[0].message, "tersimpan");
    std::fs::remove_file(&path).ok();
}

#[test]
fn device_registry_lookup_by_id_and_external_id() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let meta = crate::devices::DeviceMeta::from_new(new_device("Node B", Some("ESP-B"))).unwrap();
    p.register_device(meta.clone()).unwrap();

    assert_eq!(p.device(&meta.device_id).unwrap(), Some(meta.clone()));
    assert_eq!(p.device_by_external("ESP-B").unwrap(), Some(meta));
    assert!(p.device(&DeviceId::new()).unwrap().is_none());
    assert!(p.device_by_external("tidak-ada").unwrap().is_none());
}

#[test]
fn external_id_cannot_belong_to_two_devices() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let first = crate::devices::DeviceMeta::from_new(new_device("Satu", Some("ESP-X"))).unwrap();
    let second = crate::devices::DeviceMeta::from_new(new_device("Dua", Some("ESP-X"))).unwrap();
    p.register_device(first.clone()).unwrap();
    assert!(matches!(
        p.register_device(second),
        Err(ContractError::Validation(_))
    ));
    assert_eq!(p.list_devices().unwrap(), vec![first]);
}

#[test]
fn registering_a_device_again_updates_it() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let mut meta = crate::devices::DeviceMeta::from_new(new_device("Lama", None)).unwrap();
    p.register_device(meta.clone()).unwrap();
    meta.name = "Baru".into();
    p.register_device(meta.clone()).unwrap();
    let all = p.list_devices().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, "Baru");
}

#[test]
fn readings_are_queried_per_device_not_mixed() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    let t0 = Utc::now() - Duration::hours(1);
    let (dev_a, dev_b) = (DeviceId::new(), DeviceId::new());
    for (device, ph) in [(dev_a, 4.0_f32), (dev_b, 6.5_f32)] {
        let mut r = reading(plot, t0);
        r.device_id = device;
        r.ph = ph;
        p.ingest_checked(r).unwrap();
    }
    let a = p.window_for_device(&dev_a, t0, Utc::now()).unwrap();
    let b = p.window_for_device(&dev_b, t0, Utc::now()).unwrap();
    assert_eq!((a.len(), b.len()), (1, 1));
    assert_eq!(a[0].ph, 4.0);
    assert_eq!(b[0].ph, 6.5);
    assert_eq!(
        p.latest_for_device(&dev_b).unwrap().map(|r| r.ph),
        Some(6.5)
    );
}

#[test]
fn latest_usable_for_device_skips_bad_reading() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    let device = DeviceId::new();
    let t0 = Utc::now() - Duration::hours(1);
    let mut good = reading(plot, t0);
    good.device_id = device;
    let mut bad = reading(plot, t0 + Duration::minutes(5));
    bad.device_id = device;
    bad.quality = QualityFlag::Bad;
    p.ingest_checked(good).unwrap();
    p.ingest_checked(bad).unwrap();

    let usable = p.latest_usable_for_device(&device).unwrap().unwrap();
    assert_eq!(usable.ts.timestamp_millis(), t0.timestamp_millis());
    let newest = p.latest_for_device(&device).unwrap().unwrap();
    assert_eq!(newest.quality, QualityFlag::Bad);
}

#[test]
fn quality_and_level_text_round_trip() {
    for q in [
        QualityFlag::Good,
        QualityFlag::Suspect,
        QualityFlag::Bad,
        QualityFlag::Calibrating,
    ] {
        assert_eq!(quality_from_text(quality_text(q)), Some(q));
    }
    for l in [AlertLevel::Info, AlertLevel::Warning, AlertLevel::Critical] {
        assert_eq!(level_from_text(level_text(l)), Some(l));
    }
    assert!(quality_from_text("aneh").is_none());
    assert!(level_from_text("aneh").is_none());
}

#[test]
fn nutrient_category_text_round_trip() {
    for c in [
        NutrientCategory::TooLittle,
        NutrientCategory::Ideal,
        NutrientCategory::TooMuch,
    ] {
        assert_eq!(nutrient_from_text(nutrient_text(c)), Some(c));
    }
    assert!(nutrient_from_text("aneh").is_none());
}

#[test]
fn calibrating_and_bad_are_stored_but_skipped_by_latest_usable() {
    let p = SqlitePlatform::open_in_memory().unwrap();
    let plot = PlotId::new();
    let device = DeviceId::new();
    let t0 = Utc::now() - Duration::hours(1);

    let mut good = reading(plot, t0);
    good.device_id = device;
    good.npk_pct = 25.0;
    good.npk_category = NutrientCategory::TooLittle;

    let mut cal = reading(plot, t0 + Duration::minutes(5));
    cal.device_id = device;
    cal.quality = QualityFlag::Calibrating;

    let mut bad = reading(plot, t0 + Duration::minutes(10));
    bad.device_id = device;
    bad.quality = QualityFlag::Bad;

    assert!(p.ingest_checked(good).unwrap());
    assert!(p.ingest_checked(cal).unwrap());
    assert!(p.ingest_checked(bad).unwrap());

    let all = p.window_for_device(&device, t0, Utc::now()).unwrap();
    assert_eq!(all.len(), 3);

    let usable = p.latest_usable_for_device(&device).unwrap().unwrap();
    assert_eq!(usable.npk_pct, 25.0);
    assert_eq!(usable.npk_category, NutrientCategory::TooLittle);
}

#[test]
fn old_database_without_npk_columns_is_migrated() {
    let path = temp_db_path();
    let device = DeviceId::new();
    let plot = PlotId::new();
    let ts = Utc::now() - Duration::minutes(10);
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE readings (
                device_id   TEXT    NOT NULL,
                plot_id     TEXT    NOT NULL,
                ts_ms       INTEGER NOT NULL,
                moisture    REAL    NOT NULL,
                temperature REAL    NOT NULL,
                ph          REAL    NOT NULL,
                ec          REAL    NOT NULL,
                quality     TEXT    NOT NULL,
                PRIMARY KEY (device_id, ts_ms)
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO readings
             (device_id, plot_id, ts_ms, moisture, temperature, ph, ec, quality)
             VALUES (?1, ?2, ?3, 55.0, 26.0, 4.2, 0.4, 'good')",
            params![device.to_string(), plot.to_string(), ts.timestamp_millis()],
        )
        .unwrap();
    }

    let p = SqlitePlatform::open(&path).unwrap();
    let old = p.latest_for_device(&device).unwrap().unwrap();
    assert_eq!(old.npk_pct, 0.0);
    assert_eq!(old.npk_category, NutrientCategory::Ideal);

    let mut newer = reading(plot, Utc::now() - Duration::minutes(1));
    newer.device_id = device;
    newer.npk_pct = 82.0;
    newer.npk_category = NutrientCategory::TooMuch;
    assert!(p.ingest_checked(newer).unwrap());

    let latest = p.latest_for_device(&device).unwrap().unwrap();
    assert_eq!(latest.npk_pct, 82.0);
    assert_eq!(latest.npk_category, NutrientCategory::TooMuch);
    std::fs::remove_file(&path).ok();
}
