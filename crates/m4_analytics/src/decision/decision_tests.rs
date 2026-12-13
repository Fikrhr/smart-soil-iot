use super::*;
use chrono::{Duration, Utc};
use soil_contracts::{DeviceId, PlotId, QualityFlag, SoilReading};

fn window(rows: &[(f32, f32, QualityFlag)]) -> ReadingWindow {
    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let t0 = Utc::now();
    ReadingWindow {
        plot_id: plot,
        from: t0,
        to: t0 + Duration::minutes(rows.len() as i64),
        readings: rows
            .iter()
            .enumerate()
            .map(|(i, &(m, ph, q))| SoilReading {
                device_id: dev,
                plot_id: plot,
                ts: t0 + Duration::minutes(i as i64),
                moisture_pct: m,
                temperature_c: 27.0,
                npk_pct: 50.0,
                npk_category: soil_contracts::reading::NutrientCategory::Ideal,
                ph,
                ec_ms_cm: 0.5,
                quality: q,
            })
            .collect(),
    }
}

#[test]
fn prescribes_both_actions_for_dry_acidic_soil() {
    let w = window(&[
        (50.0, 5.0, QualityFlag::Good),
        (38.0, 5.0, QualityFlag::Good),
    ]);
    let p = prescribe(&w, &DecisionConfig::default()).unwrap();
    // irigasi memakai pembacaan TERAKHIR (38%), bukan rata-rata (44%)
    assert!((p.current_moisture_pct - 38.0).abs() < 1e-3);
    assert_eq!(p.irrigation.unwrap().recommended_duration_minutes, 192);
    assert!(matches!(
        p.amendment,
        Some(AmendmentAction::ApplyAgriculturalLime { .. })
    ));
}

#[test]
fn prescribes_nothing_when_everything_is_fine() {
    let w = window(&[(75.0, 6.4, QualityFlag::Good)]);
    let p = prescribe(&w, &DecisionConfig::default()).unwrap();
    assert!(p.irrigation.is_none());
    assert!(p.amendment.is_none());
}

#[test]
fn ignores_bad_quality_readings() {
    // pembacaan Bad (outlier) tidak boleh ikut menurunkan rata-rata
    let w = window(&[(75.0, 6.4, QualityFlag::Good), (0.0, 1.0, QualityFlag::Bad)]);
    let p = prescribe(&w, &DecisionConfig::default()).unwrap();
    assert_eq!(p.sample_count, 1);
    assert!(p.irrigation.is_none());
}

#[test]
fn irrigation_follows_latest_reading_not_the_mean() {
    // rata-rata 60% (tidak perlu siram) tetapi pembacaan terakhir 30% (kering)
    let w = window(&[
        (80.0, 5.0, QualityFlag::Good),
        (70.0, 5.0, QualityFlag::Good),
        (30.0, 5.0, QualityFlag::Good),
    ]);
    let p = prescribe(&w, &DecisionConfig::default()).unwrap();
    assert!(p.irrigation.is_some());
}

#[test]
fn empty_usable_data_is_an_error() {
    let w = window(&[(50.0, 5.0, QualityFlag::Bad)]);
    assert_eq!(
        prescribe(&w, &DecisionConfig::default()),
        Err(SoilError::EmptyDataset)
    );
}

#[test]
fn prescription_includes_confidence_and_deterministic_provenance() {
    let w = window(&[
        (50.0, 5.0, QualityFlag::Good),
        (38.0, 5.0, QualityFlag::Good),
        (36.0, 5.0, QualityFlag::Good),
    ]);
    let cfg = DecisionConfig::default();
    let first = prescribe(&w, &cfg).unwrap();
    let second = prescribe(&w, &cfg).unwrap();

    assert_eq!(first, second);
    assert!((first.confidence.value() - 0.1).abs() < 1e-6);
    assert_eq!(first.provenance.source, crate::ID);
    assert_eq!(first.provenance.version, crate::VERSION);
    assert_eq!(first.provenance.method, "functional_dss_m4");
    assert_eq!(first.provenance.generated_at, w.to);
    assert!(first.provenance.inputs.iter().any(|s| s == "samples=3"));
}

#[test]
fn suspect_readings_lower_prescription_confidence() {
    let good = window(&[
        (50.0, 5.0, QualityFlag::Good),
        (38.0, 5.0, QualityFlag::Good),
        (36.0, 5.0, QualityFlag::Good),
        (35.0, 5.0, QualityFlag::Good),
    ]);
    let suspect = window(&[
        (50.0, 5.0, QualityFlag::Suspect),
        (38.0, 5.0, QualityFlag::Suspect),
        (36.0, 5.0, QualityFlag::Suspect),
        (35.0, 5.0, QualityFlag::Suspect),
    ]);

    let p_good = prescribe(&good, &DecisionConfig::default()).unwrap();
    let p_suspect = prescribe(&suspect, &DecisionConfig::default()).unwrap();

    assert!(p_suspect.confidence.value() < p_good.confidence.value());
    assert!((p_suspect.confidence.value() - (2.0 / 30.0)).abs() < 1e-6);
}
