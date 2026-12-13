use super::*;

fn find(risks: &[RiskScore], kind: RiskKind) -> Option<&RiskScore> {
    risks.iter().find(|r| r.kind == kind)
}

fn inputs(m: f32, ph: Option<f32>, ec: Option<f32>) -> RiskInputs {
    RiskInputs {
        mean_moisture: m,
        mean_ph: ph,
        mean_ec: ec,
    }
}

fn level_of(risks: &[RiskScore], kind: RiskKind) -> RiskLevel {
    find(risks, kind)
        .map(|r| r.level)
        .expect("risiko harus ada")
}

#[test]
fn legacy_evaluate_risks_returns_only_moisture_risks() {
    let risks = evaluate_risks(60.0, Confidence::new(1.0));
    assert_eq!(risks.len(), 2);
    assert!(find(&risks, RiskKind::PhShift).is_none());
    assert!(find(&risks, RiskKind::EcAnomaly).is_none());
}

#[test]
fn missing_ph_and_ec_are_skipped() {
    let risks = evaluate_risks_full(&inputs(60.0, None, None), Confidence::new(1.0));
    assert_eq!(risks.len(), 2);
}

#[test]
fn peat_baseline_is_low_risk_for_all_kinds() {
    let risks = evaluate_risks_full(&inputs(60.0, Some(4.0), Some(0.5)), Confidence::new(1.0));
    assert_eq!(risks.len(), 4);
    assert!(risks.iter().all(|r| r.level == RiskLevel::Low));
}

#[test]
fn acidic_mean_ph_raises_ph_shift() {
    let risks = evaluate_risks_full(&inputs(60.0, Some(2.3), Some(0.5)), Confidence::new(1.0));
    assert_eq!(level_of(&risks, RiskKind::PhShift), RiskLevel::High);
}

#[test]
fn alkaline_mean_ph_is_critical_ph_shift() {
    let risks = evaluate_risks_full(&inputs(60.0, Some(7.0), Some(0.5)), Confidence::new(1.0));
    assert_eq!(level_of(&risks, RiskKind::PhShift), RiskLevel::Critical);
}

#[test]
fn ph_inside_ideal_band_has_zero_score() {
    for ph in [3.0_f32, 4.0, 5.0] {
        let risks = evaluate_risks_full(&inputs(60.0, Some(ph), None), Confidence::new(1.0));
        let s = find(&risks, RiskKind::PhShift).expect("PhShift harus ada");
        assert_eq!(s.level, RiskLevel::Low, "pH {ph}");
    }
}

#[test]
fn high_ec_raises_ec_anomaly() {
    let medium = evaluate_risks_full(&inputs(60.0, Some(4.0), Some(2.2)), Confidence::new(1.0));
    assert_eq!(level_of(&medium, RiskKind::EcAnomaly), RiskLevel::Medium);
    let critical = evaluate_risks_full(&inputs(60.0, Some(4.0), Some(4.0)), Confidence::new(1.0));
    assert_eq!(
        level_of(&critical, RiskKind::EcAnomaly),
        RiskLevel::Critical
    );
}

#[test]
fn custom_config_changes_ph_band() {
    let cfg = RiskConfig {
        ph_ideal_min: 4.0,
        ..RiskConfig::default()
    };
    let risks = evaluate_risks_with(&inputs(60.0, Some(3.5), None), Confidence::new(1.0), &cfg);
    assert_eq!(level_of(&risks, RiskKind::PhShift), RiskLevel::Medium);
}

#[test]
fn extreme_values_keep_scores_finite_and_in_range() {
    for i in [
        inputs(100.0, Some(0.0), Some(1000.0)),
        inputs(0.0, Some(14.0), Some(0.0)),
    ] {
        for r in evaluate_risks_full(&i, Confidence::new(1.0)) {
            assert!(r.score.is_finite());
            assert!((0.0..=1.0).contains(&r.score), "{:?}", r.kind);
        }
    }
}

#[test]
fn moisture_scores_follow_referenced_limits() {
    for (moisture, kind, expected) in [
        (37.4, RiskKind::Dryness, 0.0),
        (32.2, RiskKind::Dryness, 1.0),
        (79.9, RiskKind::Waterlogging, 0.0),
        (87.9, RiskKind::Waterlogging, 1.0),
    ] {
        let risks = evaluate_risks(moisture, Confidence::new(1.0));
        let s = find(&risks, kind).expect("risiko harus ada");
        assert!((s.score - expected).abs() < 1e-4, "kelembapan {moisture}");
    }
}
