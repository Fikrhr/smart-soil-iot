use super::*;
use crate::decision::{prescribe, DecisionConfig};
use crate::pipeline::process_soil_pipeline;
use chrono::{Duration, Utc};
use soil_contracts::{DeviceId, PlotId, QualityFlag, SoilReading};

fn window(moisture: f32, ph: f32) -> ReadingWindow {
    let (dev, plot) = (DeviceId::new(), PlotId::new());
    let t0 = Utc::now();
    ReadingWindow {
        plot_id: plot,
        from: t0,
        to: t0 + Duration::minutes(30),
        readings: (0..30)
            .map(|i| SoilReading {
                device_id: dev,
                plot_id: plot,
                ts: t0 + Duration::minutes(i),
                moisture_pct: moisture,
                temperature_c: 27.0,
                npk_pct: 50.0,
                npk_category: soil_contracts::reading::NutrientCategory::Ideal,
                ph,
                ec_ms_cm: 0.5,
                quality: QualityFlag::Good,
            })
            .collect(),
    }
}

fn render(moisture: f32, ph: f32, sqi: Option<f32>, color: bool) -> String {
    let w = window(moisture, ph);
    let a = process_soil_pipeline(&w).unwrap();
    let p = prescribe(&w, &DecisionConfig::default()).unwrap();
    render_dashboard(
        &DashboardView {
            window: &w,
            analysis: &a,
            prescription: &p,
            sqi,
        },
        &RenderOptions {
            color,
            ..Default::default()
        },
    )
}

#[test]
fn bar_has_fixed_width_and_clamps() {
    assert_eq!(bar(0.5, 10), "[#####-----]");
    assert_eq!(bar(-3.0, 4), "[----]");
    assert_eq!(bar(9.0, 4), "[####]");
    assert_eq!(bar(f32::NAN, 4), "[----]");
}

#[test]
fn chart_handles_empty_constant_and_single_point() {
    assert!(ascii_chart(&[], 40, 6, None).contains("tidak ada data"));
    let flat = ascii_chart(&[50.0; 20], 40, 6, None);
    assert_eq!(flat.matches('*').count(), 20);
    let one = ascii_chart(&[42.0], 40, 6, None);
    assert_eq!(one.matches('*').count(), 1);
}

#[test]
fn chart_puts_peak_on_top_row_and_valley_on_bottom() {
    let out = ascii_chart(&[0.0, 10.0, 0.0], 3, 5, None);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].contains('*')); // puncak
    assert!(lines[4].contains('*')); // lembah
}

#[test]
fn min_span_flattens_tiny_noise_and_keeps_labels_readable() {
    let out = ascii_chart_with_span(&[4.50, 4.53, 4.47, 4.51], 4, 5, None, 1.0);
    let rows_with_points = out.lines().filter(|l| l.contains('*')).count();
    assert_eq!(rows_with_points, 1, "noise 0.06 harus tampak datar:\n{out}");
    // dua label sumbu-y berbeda dan tidak negatif untuk parameter non-negatif
    let labels: Vec<&str> = out.lines().filter_map(|l| l.split('|').next()).collect();
    assert_ne!(labels[0].trim(), labels[4].trim());
    assert!(!out.contains('-') || !labels[4].contains('-'));
}

#[test]
fn chart_draws_reference_line() {
    let out = ascii_chart(&[30.0, 31.0, 32.0], 3, 6, Some(70.0));
    assert!(out.contains("..."));
}

#[test]
fn dry_soil_dashboard_shows_irrigation_and_data_from_pipeline() {
    let s = render(38.0, 6.4, None, false);
    assert!(s.contains("80.0 L/m2 selama 192 menit"));
    assert!(s.contains("belum tersedia"));
    assert!(s.contains("m4.threshold_risk"));
    assert!(!s.contains('\x1b'));
}

#[test]
fn acidic_soil_dashboard_shows_lime() {
    let s = render(75.0, 5.3, Some(64.0), false);
    assert!(s.contains("kapur dolomit 275 g/m2"));
    assert!(s.contains("64.0/100"));
    assert!(s.contains("Tidak perlu: kelembapan"));
}

#[test]
fn color_mode_emits_ansi() {
    let s = render(95.0, 6.4, None, true);
    assert!(s.contains('\x1b'));
}

// ---------- kontrak UI: tidak ada data tertanam ----------

fn probe_inputs() -> (ReadingWindow, AnalysisResult, Prescription) {
    use crate::decision::IrrigationRecommendation;
    use soil_contracts::{Anomaly, Confidence, Provenance, RiskScore, Trend};

    let w = window(38.0, 5.0);
    let c = Confidence::new(0.83);
    let analysis = AnalysisResult {
        plot_id: w.plot_id,
        window_from: w.from,
        window_to: w.to,
        risks: vec![
            RiskScore {
                kind: RiskKind::Dryness,
                score: 0.37,
                level: RiskLevel::Medium,
                confidence: c,
            },
            RiskScore {
                kind: RiskKind::PhShift,
                score: 0.61,
                level: RiskLevel::High,
                confidence: c,
            },
            RiskScore {
                kind: RiskKind::EcAnomaly,
                score: 0.12,
                level: RiskLevel::Low,
                confidence: c,
            },
        ],
        anomalies: vec![Anomaly {
            ts: w.from,
            parameter: Parameter::Ph,
            description: "ANOMALI-UJI-123".into(),
            severity: RiskLevel::Critical,
        }],
        trends: vec![
            Trend {
                parameter: Parameter::Moisture,
                direction: TrendDirection::Falling,
                slope_per_hour: -1.23,
                confidence: c,
            },
            Trend {
                parameter: Parameter::Ph,
                direction: TrendDirection::Rising,
                slope_per_hour: 0.45,
                confidence: c,
            },
            Trend {
                parameter: Parameter::Ec,
                direction: TrendDirection::Stable,
                slope_per_hour: 0.07,
                confidence: c,
            },
            Trend {
                parameter: Parameter::Temperature,
                direction: TrendDirection::Rising,
                slope_per_hour: 0.99,
                confidence: c,
            },
        ],
        sample_count: 30,
        provenance: Provenance {
            source: "uji.sumber".into(),
            version: "9.9.9".into(),
            method: "metode-uji".into(),
            inputs: vec![],
            generated_at: w.from,
        },
    };
    let prescription = Prescription {
        sample_count: 30,
        current_moisture_pct: 41.5,
        mean_ph: 3.2,
        irrigation: Some(IrrigationRecommendation {
            water_volume_liters_per_m2: 12.3,
            recommended_duration_minutes: 45,
            moisture_deficit_pct: 4.9,
            reason: "ALASAN-IRIGASI-UJI".into(),
        }),
        amendment: Some(AmendmentAction::ApplyAgriculturalLime {
            grams_per_m2: 321.0,
            target_ph: 4.5,
            rationale: "ALASAN-AMELIORASI-UJI".into(),
        }),
        confidence: c,
        provenance: Provenance {
            source: "uji.sumber".into(),
            version: "9.9.9".into(),
            method: "metode-dss-uji".into(),
            inputs: vec![],
            generated_at: w.to,
        },
    };
    (w, analysis, prescription)
}

fn render_inputs(
    w: &ReadingWindow,
    a: &AnalysisResult,
    p: &Prescription,
    sqi: Option<f32>,
) -> String {
    render_dashboard(
        &DashboardView {
            window: w,
            analysis: a,
            prescription: p,
            sqi,
        },
        &RenderOptions {
            color: false,
            ..Default::default()
        },
    )
}

fn render_probe(sqi: Option<f32>) -> String {
    let (w, a, p) = probe_inputs();
    render_inputs(&w, &a, &p, sqi)
}

#[test]
fn contract_every_displayed_value_comes_from_the_inputs() {
    let s = render_probe(Some(73.5));
    for expected in [
        "0.37",
        "0.61",
        "0.12",
        "0.83", // skor risiko dan kepercayaan
        "-1.23",
        "+0.45",
        "+0.07",
        "+0.99", // tren tiap parameter
        "ANOMALI-UJI-123",
        "uji.sumber",
        "9.9.9",
        "metode-uji",
        "41.5",
        "3.20", // ringkasan Prescription
        "12.3 L/m2 selama 45 menit",
        "ALASAN-IRIGASI-UJI",
        "kapur dolomit 321 g/m2",
        "ALASAN-AMELIORASI-UJI",
        "73.5/100", // SQI yang disuplai pemanggil
    ] {
        assert!(s.contains(expected), "tidak ditemukan di layar: {expected}");
    }
    // nilai bawaan dari pipeline asli tidak boleh muncul pada masukan buatan
    assert!(!s.contains("m4.threshold_risk"));
    assert!(!s.contains("belum tersedia"));
}

#[test]
fn contract_different_inputs_give_different_screens() {
    let a = render_probe(Some(10.0));
    let b = render_probe(Some(90.0));
    assert_ne!(a, b);
}

#[test]
fn contract_same_inputs_give_identical_output() {
    let (w, a, p) = probe_inputs();
    assert_eq!(
        render_inputs(&w, &a, &p, None),
        render_inputs(&w, &a, &p, None)
    );
}

#[test]
fn contract_render_code_has_no_clock_or_random_source() {
    let src = include_str!("presentation.rs");
    let prod = src.split("#[cfg(test)]").next().unwrap();
    for banned in [
        "Utc::now",
        "SystemTime",
        "thread_rng",
        "FakeSensorGenerator",
    ] {
        assert!(!prod.contains(banned), "kode render memakai {banned}");
    }
}

// ---------- tampilan multi-parameter ----------

#[test]
fn multi_param_view_shows_moisture_ph_and_ec_panels() {
    let s = render_probe(None);
    assert!(s.contains(" KELEMBAPAN (%)"));
    assert!(s.contains(" pH\n") || s.contains(" pH   "));
    assert!(s.contains(" EC (mS/cm)"));
    // status tiap panel mengikuti risiko yang bersangkutan
    assert!(s.contains("TINGGI   pergeseran pH") || s.contains("TINGGI   Pergeseran pH"));
    assert!(s.contains("AMAN     (skor risiko tertinggi 0.12)"));
    // suhu tidak punya panel, trennya tampil di bagian tersendiri
    assert!(s.contains("TREN PARAMETER LAIN"));
    assert!(s.contains("Suhu"));
}

#[test]
fn reference_lines_follow_the_prescription() {
    let s = render_probe(None);
    assert!(s.contains(". = target irigasi"));
    assert!(s.contains(". = target pH ameliorasi"));
}

#[test]
fn empty_window_does_not_panic_and_reports_missing_data() {
    let (mut w, a, p) = probe_inputs();
    w.readings.clear();
    let s = render_dashboard(
        &DashboardView {
            window: &w,
            analysis: &a,
            prescription: &p,
            sqi: None,
        },
        &RenderOptions::default(),
    );
    assert_eq!(s.matches("parameter ini tidak ada di data").count(), 3);
}
