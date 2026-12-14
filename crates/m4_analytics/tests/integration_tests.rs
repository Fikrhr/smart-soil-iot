//! Integration test M4: fixture historis 24 jam (10 menit per sampel) dianalisis lewat
//! pipeline lengkap, plus kasus tepi. Jalankan dengan `-- --nocapture` untuk melihat
//! ringkasan 3 skenario demo.

use chrono::{DateTime, Duration, TimeZone, Utc};
use m4_analytics::analytics::anomaly::is_physically_valid;
use m4_analytics::error::SoilError;
use m4_analytics::pipeline::process_soil_pipeline;
use m4_analytics::ThresholdAnalyzer;
use soil_contracts::mock::InMemoryReadingStore;
use soil_contracts::{
    AnalysisResult, Analyzer, DeviceId, Parameter, PlotId, QualityFlag, ReadingSink, ReadingSource,
    ReadingWindow, RiskKind, RiskLevel, SoilReading,
};

const NORMAL: &str = include_str!("fixtures/normal_peat.json");
const WATERLOGGING: &str = include_str!("fixtures/critical_waterlogging.json");
const DROUGHT: &str = include_str!("fixtures/critical_drought.json");
const CHEMICAL: &str = include_str!("fixtures/chemical_anomaly.json");

const ALL_RISKS: [RiskKind; 4] = [
    RiskKind::Waterlogging,
    RiskKind::Dryness,
    RiskKind::PhShift,
    RiskKind::EcAnomaly,
];

// ---------- helper ----------

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()
}

/// `values` = [kelembapan, suhu, pH, EC].
fn reading(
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
        temperature_c: values[1],
        npk_pct: 50.0,
        npk_category: soil_contracts::reading::NutrientCategory::Ideal,
        ph: values[2],
        ec_ms_cm: values[3],
        quality,
    }
}

fn window_of(readings: Vec<SoilReading>, plot: PlotId, interval_min: i64) -> ReadingWindow {
    let from = t0();
    let to = from + Duration::minutes(interval_min * readings.len() as i64);
    ReadingWindow {
        plot_id: plot,
        from,
        to,
        readings,
    }
}

fn load_fixture(raw: &str) -> ReadingWindow {
    let doc: serde_json::Value = serde_json::from_str(raw).expect("fixture JSON harus valid");
    let interval = doc["interval_minutes"]
        .as_i64()
        .expect("interval_minutes wajib ada");
    let rows = doc["rows"].as_array().expect("rows wajib ada");
    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let readings: Vec<SoilReading> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let cell = |k: usize| row[k].as_f64().expect("sel harus angka") as f32;
            reading(
                dev,
                plot,
                t0() + Duration::minutes(interval * i as i64),
                [cell(0), cell(1), cell(2), cell(3)],
                QualityFlag::Good,
            )
        })
        .collect();
    window_of(readings, plot, interval)
}

fn constant_window(count: usize, values: [f32; 4], quality: QualityFlag) -> ReadingWindow {
    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let readings = (0..count)
        .map(|i| {
            reading(
                dev,
                plot,
                t0() + Duration::minutes(10 * i as i64),
                values,
                quality,
            )
        })
        .collect();
    window_of(readings, plot, 10)
}

fn level_of(r: &AnalysisResult, kind: RiskKind) -> RiskLevel {
    r.risks
        .iter()
        .find(|x| x.kind == kind)
        .unwrap_or_else(|| panic!("risiko {kind:?} tidak ada"))
        .level
}

fn print_summary(title: &str, r: &AnalysisResult) {
    println!("=== {title} ===");
    for risk in &r.risks {
        println!(
            "  risiko {:?}: skor {:.2} ({:?})",
            risk.kind, risk.score, risk.level
        );
    }
    for a in &r.anomalies {
        println!("  anomali [{:?}] {}", a.severity, a.description);
    }
}

// ---------- fixture ----------

#[test]
fn fixtures_are_24h_and_physically_valid() {
    for (name, raw) in [
        ("normal", NORMAL),
        ("waterlogging", WATERLOGGING),
        ("drought", DROUGHT),
        ("chemical", CHEMICAL),
    ] {
        let w = load_fixture(raw);
        assert_eq!(w.readings.len(), 144, "{name}: harus 144 sampel");
        assert!(
            w.readings
                .iter()
                .all(|r| is_physically_valid(r.moisture_pct, r.ph, r.ec_ms_cm)),
            "{name}: ada nilai di luar batas fisik"
        );
    }
}

// ---------- 3 skenario demo ----------

#[test]
fn scenario_normal_has_low_risk_and_no_anomaly() {
    let r = process_soil_pipeline(&load_fixture(NORMAL)).expect("pipeline harus sukses");
    print_summary("Skenario Normal", &r);
    assert!(r.anomalies.is_empty());
    for kind in ALL_RISKS {
        assert_eq!(level_of(&r, kind), RiskLevel::Low, "{kind:?}");
    }
}

#[test]
fn scenario_critical_waterlogging_is_high_risk_with_anomaly() {
    let r = process_soil_pipeline(&load_fixture(WATERLOGGING)).expect("pipeline harus sukses");
    print_summary("Skenario Kritis Kelembapan (genangan)", &r);
    assert!(level_of(&r, RiskKind::Waterlogging) >= RiskLevel::High);
    assert_eq!(level_of(&r, RiskKind::Dryness), RiskLevel::Low);
    assert_eq!(level_of(&r, RiskKind::PhShift), RiskLevel::Low);
    assert_eq!(level_of(&r, RiskKind::EcAnomaly), RiskLevel::Low);
    assert!(r
        .anomalies
        .iter()
        .any(|a| a.parameter == Parameter::Moisture));
}

#[test]
fn scenario_critical_drought_is_high_dryness_risk() {
    let r = process_soil_pipeline(&load_fixture(DROUGHT)).expect("pipeline harus sukses");
    print_summary("Skenario Kritis Kelembapan (kekeringan)", &r);
    assert!(level_of(&r, RiskKind::Dryness) >= RiskLevel::High);
    assert_eq!(level_of(&r, RiskKind::Waterlogging), RiskLevel::Low);
    assert_eq!(level_of(&r, RiskKind::EcAnomaly), RiskLevel::Low);
}

#[test]
fn scenario_chemical_anomaly_detects_acid_shock_and_salinity() {
    let r = process_soil_pipeline(&load_fixture(CHEMICAL)).expect("pipeline harus sukses");
    print_summary("Skenario Anomali Kimiawi", &r);

    let ph: Vec<_> = r
        .anomalies
        .iter()
        .filter(|a| a.parameter == Parameter::Ph)
        .collect();
    assert_eq!(ph.len(), 1, "harus tepat satu acid shock");
    assert!(ph[0].severity >= RiskLevel::High);
    assert!(r.anomalies.iter().any(|a| a.parameter == Parameter::Ec));

    // Rentang wajar 3,0-5,0: rata-rata pH skenario ini hanya sedikit di bawah 3,0.
    assert!(r
        .risks
        .iter()
        .any(|x| x.kind == RiskKind::PhShift && x.score > 0.0));
    assert!(level_of(&r, RiskKind::EcAnomaly) >= RiskLevel::High);
    assert_eq!(level_of(&r, RiskKind::Waterlogging), RiskLevel::Low);
    assert_eq!(level_of(&r, RiskKind::Dryness), RiskLevel::Low);
}

// ---------- alur lewat penyimpanan tiruan (pengganti M3) ----------

#[tokio::test]
async fn waterlogging_fixture_through_mock_store_and_analyzer() {
    let source = load_fixture(WATERLOGGING);
    let store = InMemoryReadingStore::new();
    for r in source.readings.clone() {
        store.ingest(r).await.expect("ingest gagal");
    }
    let window = store
        .window(&source.plot_id, source.from, source.to)
        .await
        .expect("window gagal");
    assert_eq!(window.readings.len(), source.readings.len());

    let r = ThresholdAnalyzer
        .analyze(&window)
        .await
        .expect("analisis gagal");
    assert_eq!(r.sample_count, 144);
    assert!(level_of(&r, RiskKind::Waterlogging) >= RiskLevel::High);
    assert!(r
        .anomalies
        .iter()
        .any(|a| a.parameter == Parameter::Moisture));
}

// ---------- kasus tepi ----------

#[test]
fn empty_dataset_is_rejected() {
    let w = window_of(vec![], PlotId::new(), 10);
    assert!(matches!(
        process_soil_pipeline(&w),
        Err(SoilError::EmptyDataset)
    ));
}

#[test]
fn all_bad_quality_readings_are_rejected_as_empty() {
    let w = constant_window(10, [60.0, 27.0, 4.0, 0.5], QualityFlag::Bad);
    assert!(matches!(
        process_soil_pipeline(&w),
        Err(SoilError::EmptyDataset)
    ));
}

#[test]
fn single_reading_does_not_panic_and_has_low_confidence() {
    let w = constant_window(1, [60.0, 27.0, 4.0, 0.5], QualityFlag::Good);
    let r = process_soil_pipeline(&w).expect("satu sampel harus tetap diproses");
    assert_eq!(r.sample_count, 1);
    assert!(r.risks.iter().all(|x| x.confidence.value() < 0.1));
}

#[test]
fn extreme_high_values_are_clamped_and_critical() {
    let w = constant_window(20, [100.0, 60.0, 0.0, 99.0], QualityFlag::Good);
    let r = process_soil_pipeline(&w).expect("nilai ekstrem tetap diproses");
    for risk in &r.risks {
        assert!(risk.score.is_finite());
        assert!((0.0..=1.0).contains(&risk.score), "{:?}", risk.kind);
    }
    assert_eq!(level_of(&r, RiskKind::Waterlogging), RiskLevel::Critical);
    assert_eq!(level_of(&r, RiskKind::PhShift), RiskLevel::Critical);
    assert_eq!(level_of(&r, RiskKind::EcAnomaly), RiskLevel::Critical);
    assert_eq!(level_of(&r, RiskKind::Dryness), RiskLevel::Low);
}

#[test]
fn extreme_low_moisture_and_alkaline_ph_are_critical() {
    let w = constant_window(20, [0.0, 5.0, 14.0, 0.0], QualityFlag::Good);
    let r = process_soil_pipeline(&w).expect("nilai ekstrem tetap diproses");
    for risk in &r.risks {
        assert!(risk.score.is_finite());
        assert!((0.0..=1.0).contains(&risk.score), "{:?}", risk.kind);
    }
    assert_eq!(level_of(&r, RiskKind::Dryness), RiskLevel::Critical);
    assert_eq!(level_of(&r, RiskKind::PhShift), RiskLevel::Critical);
    assert_eq!(level_of(&r, RiskKind::EcAnomaly), RiskLevel::Low);
}
