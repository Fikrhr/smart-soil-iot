//! Anggota 1: Pipeline orkestrasi fungsional monadik multi-parameter.

use chrono::{DateTime, Utc};
use soil_contracts::{AnalysisResult, Parameter, Provenance, ReadingWindow, Trend};

use crate::analytics::{anomaly, forecast, quality_weighted_confidence, sqi, statistics, trends};
use crate::error::{Result, SoilError};
use crate::{ID, VERSION};

/// Parameter tanah yang dianalisis dalam pipeline terpadu.
const MONITORED_PARAMETERS: [Parameter; 5] = [
    Parameter::Moisture,
    Parameter::Ph,
    Parameter::Ec,
    Parameter::Temperature,
    Parameter::Npk,
];

/// Ukuran jendela perataan SMA untuk mereduksi jitter noise sensor.
const SMA_WINDOW: usize = 3;

/// Mengambil deret parameter yang bernilai finite dan mengurutkannya secara kronologis.
fn ordered_finite_series(window: &ReadingWindow, param: Parameter) -> Vec<(DateTime<Utc>, f32)> {
    let mut series: Vec<(DateTime<Utc>, f32)> = window
        .series(param)
        .into_iter()
        .filter(|(_, v)| v.is_finite())
        .collect();
    series.sort_by_key(|&(ts, _)| ts);
    series
}

/// Menghaluskan deret waktu sensor menggunakan closure SMA murni fungsional.
/// ponytail: SMA jendela 3 mereduksi noise sesaat; upgrade ke bobot adaptif saat frekuensi sensor dinamis.
fn smooth_series(series: &[(DateTime<Utc>, f32)]) -> Vec<(DateTime<Utc>, f32)> {
    if series.len() < SMA_WINDOW {
        return series.to_vec();
    }
    let raw_f64: Vec<f64> = series.iter().map(|(_, v)| f64::from(*v)).collect();
    let sma_calc = statistics::simple_moving_average(SMA_WINDOW);
    let smoothed = sma_calc(&raw_f64);

    series
        .iter()
        .zip(smoothed)
        .map(|(&(ts, raw), avg)| (ts, avg.map(|a| a as f32).unwrap_or(raw)))
        .collect()
}

/// Ringkasan statistik per parameter hasil ekstraksi monadik pipeline.
struct ParamSummary {
    param: Parameter,
    /// Rata-rata seluruh jendela historis (dipakai untuk ringkasan provenance).
    mean: Option<f32>,
    /// Nilai terkini hasil penghalusan SMA-3 (dipakai untuk evaluasi risiko & SQI saat ini).
    latest: Option<f32>,
    trend: Option<Trend>,
}

/// Jalankan pipeline analitik fungsional secara monadik tanpa mutasi variabel.
///
/// Parameter `window: &ReadingWindow` (dari `soil_contracts`) adalah wadah kumpulan
/// data pembacaan sensor milik satu petak (`plot_id`) pada rentang waktu `from..to`.
/// Pipeline mengekstrak deret tiap parameter lewat `window.series(param)`, menghaluskannya
/// dengan SMA-3, lalu menghitung rata-rata jendela (historis), kondisi terkini terhaluskan
/// (`latest` untuk skor risiko & SQI agar transisi kering↔jenuh tidak tertutupi rata-rata
/// 24 jam), tren (`trends::evaluate_trend`), prakiraan 12 jam (`forecast::forecast_soil`),
/// dan deteksi anomali.
pub fn process_soil_pipeline(window: &ReadingWindow) -> Result<AnalysisResult> {
    let moisture = ordered_finite_series(window, Parameter::Moisture);
    if moisture.is_empty() {
        return Err(SoilError::EmptyDataset);
    }

    let confidence = quality_weighted_confidence(window);

    // Evaluasi setiap parameter terpantau (Moisture, Ph, Ec, Temperature, Npk) secara fungsional:
    // parameter yang tidak punya data valid di-skip oleh `filter_map`, sisanya diurutkan,
    // dihaluskan (SMA-3), lalu dihitung rata-rata jendela, nilai terkini terhaluskan, dan tren per jam.
    let per_param: Vec<ParamSummary> = MONITORED_PARAMETERS
        .iter()
        .filter_map(|&param| {
            let raw = ordered_finite_series(window, param);
            if raw.is_empty() {
                return None;
            }
            let smoothed = smooth_series(&raw);
            let vals_f64: Vec<f64> = smoothed.iter().map(|(_, v)| f64::from(*v)).collect();
            let mean = statistics::mean(&vals_f64).map(|avg| avg as f32);
            let latest = smoothed.last().map(|&(_, v)| v);
            let trend = trends::evaluate_trend(param, &smoothed, confidence);
            Some(ParamSummary {
                param,
                mean,
                latest,
                trend,
            })
        })
        .collect();

    // Closure pencari nilai terkini terhaluskan per parameter dari hasil `per_param`:
    // evaluasi risiko & SQI memakai nilai terkini SMA-3 agar perubahan kondisi tanah
    // (mis. dari kering 0% menjadi tergenang 100%) langsung tercermin dan konsisten dengan
    // deteksi anomali, prakiraan EMA, serta preskripsi DSS.
    let latest_for = |target: Parameter| -> Option<f32> {
        per_param
            .iter()
            .find_map(|item| (item.param == target).then_some(item.latest).flatten())
    };

    let param_label = |param: Parameter| match param {
        Parameter::Moisture => "mean_moisture_pct",
        Parameter::Ph => "mean_ph",
        Parameter::Ec => "mean_ec_ms_cm",
        Parameter::Temperature => "mean_temperature_c",
        Parameter::Npk => "mean_npk_pct",
    };

    let current_moisture = latest_for(Parameter::Moisture).unwrap_or(0.0);
    let current_ph = latest_for(Parameter::Ph);
    let current_ec = latest_for(Parameter::Ec);

    let sqi_inputs: Vec<String> = current_ph
        .zip(current_ec)
        .and_then(|(ph, ec)| {
            sqi::calculate_sqi(f64::from(current_moisture), f64::from(ph), f64::from(ec)).ok()
        })
        .map(|idx| {
            vec![
                format!("sqi_score={:.1}", idx.score),
                format!("sqi_category={:?}", idx.category),
            ]
        })
        .unwrap_or_default();

    let forecast_inputs: Vec<String> = forecast::forecast_soil(window)
        .ok()
        .and_then(|rep| {
            rep.horizons
                .into_iter()
                .find(|h| (h.horizon_hours - 12.0).abs() < f32::EPSILON)
        })
        .map(|h12| {
            let moisture_entry = h12
                .parameters
                .iter()
                .find(|p| p.parameter == Parameter::Moisture)
                .map(|p| format!("forecast_12h_moisture_pct={:.2}", p.predicted_value));
            let sqi_entry = h12
                .predicted_sqi
                .map(|s| format!("forecast_12h_sqi={:.1}({:?})", s.score, s.category));
            let conf_entry = Some(format!(
                "forecast_12h_confidence={:.2}",
                h12.confidence.value()
            ));
            moisture_entry
                .into_iter()
                .chain(sqi_entry)
                .chain(conf_entry)
                .collect()
        })
        .unwrap_or_default();

    let inputs: Vec<String> = [
        format!("samples={}", moisture.len()),
        format!("aggregation=sma_{SMA_WINDOW}"),
        format!("risk_basis=latest_sma_{SMA_WINDOW}"),
        format!("current_moisture_pct={current_moisture:.2}"),
    ]
    .into_iter()
    .chain(current_ph.map(|v| format!("current_ph={v:.2}")))
    .chain(current_ec.map(|v| format!("current_ec_ms_cm={v:.2}")))
    .chain(per_param.iter().filter_map(|item| {
        item.mean
            .map(|avg| format!("{}={avg:.2}", param_label(item.param)))
    }))
    .chain(sqi_inputs)
    .chain(forecast_inputs)
    .collect();

    let trends: Vec<Trend> = per_param
        .into_iter()
        .filter_map(|item| item.trend)
        .collect();

    let risks = anomaly::evaluate_risks_full(
        &anomaly::RiskInputs {
            mean_moisture: current_moisture,
            mean_ph: current_ph,
            mean_ec: current_ec,
        },
        confidence,
    );
    let anomalies = anomaly::detect_anomalies(window);

    Ok(AnalysisResult {
        plot_id: window.plot_id,
        window_from: window.from,
        window_to: window.to,
        risks,
        anomalies,
        trends,
        sample_count: moisture.len(),
        provenance: Provenance {
            source: ID.into(),
            version: VERSION.into(),
            method: "functional_pipeline_m4".into(),
            inputs,
            generated_at: window.to,
        },
    })
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
