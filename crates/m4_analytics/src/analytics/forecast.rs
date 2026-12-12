//! Prakiraan kondisi tanah multi-horizon berbasis komputasi fungsional murni.
//!
//! Mengomposisikan fungsi murni yang sudah ada di M4 (`exponential_moving_average`,
//! `standard_deviation`, `slope_per_hour`, `calculate_sqi_with`, dan `evaluate_risks_with`)
//! untuk memproyeksikan nilai parameter, Indeks Kualitas Tanah (SQI), skor risiko,
//! peluruhan tingkat keyakinan (*confidence decay*), serta estimasi waktu menuju
//! ambang kritis (*time-to-threshold*) pada beberapa horizon ke depan tanpa deep learning.

use chrono::{DateTime, Duration, Utc};
use soil_contracts::{Confidence, Parameter, ReadingWindow, RiskKind, RiskScore, TrendDirection};

use crate::analytics::anomaly::{self, RiskConfig, RiskInputs};
use crate::analytics::sqi::{self, SoilQualityIndex, SqiConfig};
use crate::analytics::{quality_weighted_confidence, statistics, trends};
use crate::error::{Result, SoilError};

/// Horizon prakiraan bawaan (dalam jam): +3j, +6j, +12j, dan +24j ke depan.
pub const DEFAULT_HORIZONS_HOURS: [f32; 4] = [3.0, 6.0, 12.0, 24.0];

/// Parameter tanah yang diproyeksikan oleh mesin prakiraan.
const FORECAST_PARAMETERS: [Parameter; 5] = [
    Parameter::Moisture,
    Parameter::Ph,
    Parameter::Ec,
    Parameter::Temperature,
    Parameter::Npk,
];

/// Kemiringan minimum per jam untuk menghitung estimasi waktu menuju ambang (ETA).
const MIN_ETA_SLOPE: f32 = 1e-4;

/// Konfigurasi prakiraan kondisi tanah multi-horizon.
#[derive(Debug, Clone)]
pub struct ForecastConfig {
    /// Faktor perataan EMA (`0.0 < alpha <= 1.0`) untuk titik awal kondisi terkini.
    pub ema_alpha: f64,
    /// Panjang jendela observasi terbaru (jam) untuk menangkap momentum tren terkini.
    pub lookback_hours: f32,
    /// Waktu paruh peluruhan keyakinan (jam): pada `h = half_life_hours`, keyakinan menjadi setengahnya.
    pub half_life_hours: f32,
    /// Ambang kelembapan (%) untuk estimasi waktu menuju genangan.
    pub moisture_wet_threshold_pct: f32,
    /// Ambang kelembapan (%) untuk estimasi waktu menuju kekeringan.
    pub moisture_dry_threshold_pct: f32,
    /// Batas maksimum ETA (jam) yang masih dianggap relevan untuk dilaporkan.
    pub max_eta_hours: f32,
    /// Konfigurasi SQI untuk mengklasifikasikan mutu tanah pada tiap horizon prediksi.
    pub sqi_config: SqiConfig,
    /// Konfigurasi risiko untuk mengevaluasi risiko tanah pada tiap horizon prediksi.
    pub risk_config: RiskConfig,
}

impl Default for ForecastConfig {
    /// Konfigurasi bawaan prakiraan multi-horizon lahan gambut.
    ///
    /// Referensi & dasar penetapan nilai:
    /// - `ema_alpha: 0.4`: parameter *Exponential Moving Average* (`0 < alpha <= 1`; Hyndman &
    ///   Athanasopoulos, 2021, *Forecasting: Principles and Practice*) — bobot 0.4 menyeimbangkan
    ///   respons terhadap perubahan terbaru dengan peredaman noise sensor.
    /// - `lookback_hours: 12.0`: setengah siklus diurnal (24 jam) untuk menangkap momentum tren
    ///   terkini tanpa terlalu terpengaruh pola cuaca hari sebelumnya.
    /// - `half_life_hours: 24.0`: batas keyakinan setengah nilai pada proyeksi 1 hari ke depan
    ///   karena ekstrapolasi linear tanpa model hujan/evapotranspirasi eksternal menurun tajam
    ///   setelah 24 jam.
    /// - `moisture_wet_threshold_pct: 85.0` & `moisture_dry_threshold_pct: 45.0`: diselaraskan
    ///   dengan ambang genangan (`WaterloggingConfig`) dan batas aman bawah lahan gambut
    ///   (`RiskConfig` / `SqiConfig`; Agus & Subiksa, 2008).
    /// - `max_eta_hours: 72.0`: batas pelaporan ETA 3 hari (di atas 72 jam ekstrapolasi linear
    ///   tidak lagi reliabel untuk pengambilan keputusan lapangan).
    fn default() -> Self {
        Self {
            ema_alpha: 0.4,
            lookback_hours: 12.0,
            half_life_hours: 24.0,
            moisture_wet_threshold_pct: 85.0,
            moisture_dry_threshold_pct: 45.0,
            max_eta_hours: 72.0,
            sqi_config: SqiConfig::default(),
            risk_config: RiskConfig::default(),
        }
    }
}

/// Hasil prakiraan satu parameter tanah pada satu horizon waktu tertentu.
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterForecast {
    pub parameter: Parameter,
    pub horizon_hours: f32,
    /// Titik awal terkini berbasis EMA pada akhir jendela data.
    pub baseline_value: f32,
    /// Nilai prediksi pada `horizon_hours` ke depan yang telah dibatasi ke domain fisik.
    pub predicted_value: f32,
    /// Batas bawah ketidakpastian (`predicted_value - margin`), dibatasi ke domain fisik.
    pub lower_bound: f32,
    /// Batas atas ketidakpastian (`predicted_value + margin`), dibatasi ke domain fisik.
    pub upper_bound: f32,
    pub slope_per_hour: f32,
    pub direction: TrendDirection,
    pub confidence: Confidence,
}

/// Prakiraan status kondisi tanah lengkap pada satu slot horizon waktu (mirip kartu prakiraan cuaca).
#[derive(Debug, Clone, PartialEq)]
pub struct HorizonSoilStatus {
    pub horizon_hours: f32,
    pub target_ts: DateTime<Utc>,
    pub parameters: Vec<ParameterForecast>,
    /// Prediksi Indeks Kualitas Tanah (SQI) dan kategorinya bila kelembapan, pH, dan EC tersedia.
    pub predicted_sqi: Option<SoilQualityIndex>,
    /// Prediksi skor risiko lahan pada horizon waktu tersebut.
    pub predicted_risks: Vec<RiskScore>,
    /// Risiko paling dominan (skor tertinggi) pada horizon waktu tersebut.
    pub dominant_risk: Option<RiskScore>,
    pub confidence: Confidence,
}

/// Estimasi waktu menuju ambang bahaya (*time-to-threshold*) berdasarkan laju perubahan terkini.
#[derive(Debug, Clone, PartialEq)]
pub struct ThresholdEta {
    pub kind: RiskKind,
    pub threshold_value: f32,
    /// Perkiraan jam menuju ambang; `0.0` berarti kondisi terkini sudah melewati ambang.
    pub estimated_hours: f32,
}

/// Laporan prakiraan kondisi tanah multi-horizon dari satu `ReadingWindow`.
#[derive(Debug, Clone, PartialEq)]
pub struct SoilForecastReport {
    pub reference_ts: DateTime<Utc>,
    pub sample_count: usize,
    pub horizons: Vec<HorizonSoilStatus>,
    pub threshold_etas: Vec<ThresholdEta>,
}

/// Membatasi nilai prediksi ke rentang fisik yang sah untuk parameter tanah terkait.
///
/// Batas fisik:
/// - `Moisture` & `Npk`: `0..=100%` (fraksi volumetrik / persentase).
/// - `Ph`: `0..=14` (skala pH kimia tanah standar).
/// - `Ec`: `>= 0.0` mS/cm (konduktivitas listrik non-negatif).
/// - `Temperature`: `-10..=70 °C` (rentang operasional fisik tanah pertanian dan sensor
///   suhu tanah seperti DS18B20 pada lingkungan tropis–subtropis).
pub fn clamp_physical(param: Parameter, value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    match param {
        Parameter::Moisture | Parameter::Npk => value.clamp(0.0, 100.0),
        Parameter::Ph => value.clamp(0.0, 14.0),
        Parameter::Ec => value.max(0.0),
        Parameter::Temperature => value.clamp(-10.0, 70.0),
    }
}

/// Meluruhkan tingkat keyakinan secara monoton seiring bertambahnya horizon prediksi.
///
/// Menggunakan peluruhan hiperbolik `base / (1 + h / half_life_hours)`:
/// pada `h = 0` nilainya sama dengan `base`, dan pada `h = half_life_hours` nilainya setengah `base`.
pub fn decay_confidence(base: Confidence, horizon_hours: f32, half_life_hours: f32) -> Confidence {
    if !horizon_hours.is_finite()
        || !half_life_hours.is_finite()
        || horizon_hours < 0.0
        || half_life_hours <= 0.0
    {
        return Confidence::new(0.0);
    }
    let factor = 1.0 + (horizon_hours / half_life_hours);
    Confidence::new(base.value() / factor)
}

fn classify_direction(param: Parameter, slope_per_hour: f32) -> TrendDirection {
    let threshold = trends::trend_threshold(param);
    if slope_per_hour > threshold {
        TrendDirection::Rising
    } else if slope_per_hour < -threshold {
        TrendDirection::Falling
    } else {
        TrendDirection::Stable
    }
}

/// *Higher-order function* yang menghasilkan closure pemroyeksi untuk satu parameter tanah.
///
/// Closure menerima `horizon_hours > 0.0` dan mengembalikan [`ParameterForecast`]
/// lengkap dengan pembatasan fisik (*clamping*), rentang ketidakpastian, dan peluruhan keyakinan.
///
/// Referensi margin ketidakpastian (`residual_std_dev * sqrt(horizon_hours)`):
/// - Hyndman & Athanasopoulos (2021), *Forecasting: Principles and Practice* (3rd ed.) —
///   pada proyeksi deret waktu dengan galat independen, standar deviasi kesalahan prediksi
///   tumbuh proporsional terhadap akar kuadrat horizon waktu (`√h`).
pub fn parameter_projector(
    parameter: Parameter,
    baseline_value: f32,
    slope_per_hour: f32,
    residual_std_dev: f32,
    base_confidence: Confidence,
    half_life_hours: f32,
) -> impl Fn(f32) -> Option<ParameterForecast> {
    let direction = classify_direction(parameter, slope_per_hour);
    move |horizon_hours: f32| {
        if !horizon_hours.is_finite()
            || horizon_hours <= 0.0
            || !baseline_value.is_finite()
            || !slope_per_hour.is_finite()
            || !half_life_hours.is_finite()
            || half_life_hours <= 0.0
        {
            return None;
        }

        let clamped_baseline = clamp_physical(parameter, baseline_value);
        let raw_predicted = clamped_baseline + slope_per_hour * horizon_hours;
        let predicted_value = clamp_physical(parameter, raw_predicted);
        let margin = if residual_std_dev.is_finite() && residual_std_dev > 0.0 {
            residual_std_dev * horizon_hours.sqrt()
        } else {
            0.0
        };

        Some(ParameterForecast {
            parameter,
            horizon_hours,
            baseline_value: clamped_baseline,
            predicted_value,
            lower_bound: clamp_physical(parameter, predicted_value - margin),
            upper_bound: clamp_physical(parameter, predicted_value + margin),
            slope_per_hour,
            direction,
            confidence: decay_confidence(base_confidence, horizon_hours, half_life_hours),
        })
    }
}

fn validate_config(cfg: &ForecastConfig) -> Result<()> {
    let ema_ok = cfg.ema_alpha.is_finite() && cfg.ema_alpha > 0.0 && cfg.ema_alpha <= 1.0;
    let timing_ok = cfg.lookback_hours.is_finite()
        && cfg.lookback_hours > 0.0
        && cfg.half_life_hours.is_finite()
        && cfg.half_life_hours > 0.0
        && cfg.max_eta_hours.is_finite()
        && cfg.max_eta_hours > 0.0;
    let moisture_ok = cfg.moisture_dry_threshold_pct.is_finite()
        && cfg.moisture_wet_threshold_pct.is_finite()
        && (0.0..=100.0).contains(&cfg.moisture_dry_threshold_pct)
        && (0.0..=100.0).contains(&cfg.moisture_wet_threshold_pct)
        && cfg.moisture_dry_threshold_pct < cfg.moisture_wet_threshold_pct;

    if !ema_ok {
        return Err(SoilError::ComputationError(
            "ema_alpha harus finite dan berada di rentang (0.0, 1.0]".into(),
        ));
    }
    if !timing_ok {
        return Err(SoilError::ComputationError(
            "lookback_hours, half_life_hours, dan max_eta_hours harus finite dan > 0".into(),
        ));
    }
    if !moisture_ok {
        return Err(SoilError::ComputationError(
            "ambang kelembapan kering/genangan tidak valid".into(),
        ));
    }
    Ok(())
}

fn validate_horizons(horizons_hours: &[f32]) -> Result<()> {
    if horizons_hours.iter().any(|h| !h.is_finite() || *h <= 0.0) {
        return Err(SoilError::ComputationError(
            "setiap horizon prakiraan harus finite dan > 0 jam".into(),
        ));
    }
    Ok(())
}

/// Mengambil deret waktu satu parameter yang bernilai finite dan terurut kronologis.
///
/// Menggunakan `sort_by_key` (*stable sort*) pada `Vec` lokal agar ringkas tanpa `BTreeMap`.
fn ordered_finite_series(window: &ReadingWindow, p: Parameter) -> Vec<(DateTime<Utc>, f32)> {
    let mut series: Vec<(DateTime<Utc>, f32)> = window
        .series(p)
        .into_iter()
        .filter(|(_, v)| v.is_finite())
        .collect();
    series.sort_by_key(|&(ts, _)| ts);
    series
}

fn recent_slice(series: &[(DateTime<Utc>, f32)], lookback_hours: f32) -> &[(DateTime<Utc>, f32)] {
    let Some(&(latest_ts, _)) = series.last() else {
        return series;
    };
    let cutoff = latest_ts
        - Duration::milliseconds((f64::from(lookback_hours) * 3_600_000.0).round() as i64);
    let start_idx = series.partition_point(|(ts, _)| *ts < cutoff);
    let candidate = &series[start_idx..];
    if trends::slope_per_hour(candidate).is_some() {
        candidate
    } else {
        series
    }
}

fn residual_std_dev(points: &[(DateTime<Utc>, f32)], slope_per_hour: f32) -> f32 {
    let Some(&(start, _)) = points.first() else {
        return 0.0;
    };
    let elapsed_hours: Vec<f64> = points
        .iter()
        .map(|(ts, _)| ts.signed_duration_since(start).num_milliseconds() as f64 / 3_600_000.0)
        .collect();
    let values: Vec<f64> = points.iter().map(|(_, v)| f64::from(*v)).collect();

    let (Some(mean_x), Some(mean_y)) =
        (statistics::mean(&elapsed_hours), statistics::mean(&values))
    else {
        return 0.0;
    };

    let slope_f64 = f64::from(slope_per_hour);
    let residuals: Vec<f64> = elapsed_hours
        .iter()
        .zip(values.iter())
        .map(|(x, y)| y - (mean_y + slope_f64 * (x - mean_x)))
        .collect();

    statistics::standard_deviation(&residuals)
        .filter(|sd| sd.is_finite())
        .map(|sd| sd as f32)
        .unwrap_or(0.0)
}

#[derive(Debug, Clone, Copy)]
struct ParameterSummary {
    parameter: Parameter,
    baseline_value: f32,
    slope_per_hour: f32,
    residual_std_dev: f32,
}

fn summarize_parameter(
    window: &ReadingWindow,
    parameter: Parameter,
    cfg: &ForecastConfig,
) -> Option<ParameterSummary> {
    let series = ordered_finite_series(window, parameter);
    if series.len() < 2 {
        return None;
    }

    let recent = recent_slice(&series, cfg.lookback_hours);
    let slope_per_hour = trends::slope_per_hour(recent)?;
    let recent_values: Vec<f64> = recent.iter().map(|(_, v)| f64::from(*v)).collect();
    let ema_fn = statistics::exponential_moving_average(cfg.ema_alpha);
    let baseline_value = ema_fn(&recent_values)
        .into_iter()
        .rev()
        .find_map(|v| v)
        .filter(|v| v.is_finite())
        .map(|v| v as f32)?;

    Some(ParameterSummary {
        parameter,
        baseline_value: clamp_physical(parameter, baseline_value),
        slope_per_hour,
        residual_std_dev: residual_std_dev(recent, slope_per_hour),
    })
}

fn compute_moisture_etas(
    moisture: Option<&ParameterSummary>,
    cfg: &ForecastConfig,
) -> Vec<ThresholdEta> {
    let Some(m) = moisture else {
        return Vec::new();
    };

    let wet_eta = if m.baseline_value >= cfg.moisture_wet_threshold_pct {
        Some(ThresholdEta {
            kind: RiskKind::Waterlogging,
            threshold_value: cfg.moisture_wet_threshold_pct,
            estimated_hours: 0.0,
        })
    } else if m.slope_per_hour > MIN_ETA_SLOPE {
        let hours = (cfg.moisture_wet_threshold_pct - m.baseline_value) / m.slope_per_hour;
        (hours.is_finite() && hours <= cfg.max_eta_hours).then_some(ThresholdEta {
            kind: RiskKind::Waterlogging,
            threshold_value: cfg.moisture_wet_threshold_pct,
            estimated_hours: hours,
        })
    } else {
        None
    };

    let dry_eta = if m.baseline_value <= cfg.moisture_dry_threshold_pct {
        Some(ThresholdEta {
            kind: RiskKind::Dryness,
            threshold_value: cfg.moisture_dry_threshold_pct,
            estimated_hours: 0.0,
        })
    } else if m.slope_per_hour < -MIN_ETA_SLOPE {
        let hours = (m.baseline_value - cfg.moisture_dry_threshold_pct) / (-m.slope_per_hour);
        (hours.is_finite() && hours <= cfg.max_eta_hours).then_some(ThresholdEta {
            kind: RiskKind::Dryness,
            threshold_value: cfg.moisture_dry_threshold_pct,
            estimated_hours: hours,
        })
    } else {
        None
    };

    wet_eta.into_iter().chain(dry_eta).collect()
}

/// Menyusun status prakiraan tanah lengkap (`HorizonSoilStatus`) untuk satu horizon waktu.
fn build_horizon_status(
    summaries: &[ParameterSummary],
    horizon_hours: f32,
    reference_ts: DateTime<Utc>,
    base_confidence: Confidence,
    cfg: &ForecastConfig,
) -> HorizonSoilStatus {
    let parameters: Vec<ParameterForecast> = summaries
        .iter()
        .filter_map(|s| {
            let project = parameter_projector(
                s.parameter,
                s.baseline_value,
                s.slope_per_hour,
                s.residual_std_dev,
                base_confidence,
                cfg.half_life_hours,
            );
            project(horizon_hours)
        })
        .collect();

    let predicted_for = |target: Parameter| -> Option<f32> {
        parameters
            .iter()
            .find(|p| p.parameter == target)
            .map(|p| p.predicted_value)
    };

    let pred_moisture = predicted_for(Parameter::Moisture);
    let pred_ph = predicted_for(Parameter::Ph);
    let pred_ec = predicted_for(Parameter::Ec);
    let confidence = decay_confidence(base_confidence, horizon_hours, cfg.half_life_hours);

    let predicted_sqi = pred_moisture
        .zip(pred_ph)
        .zip(pred_ec)
        .and_then(|((m, ph), ec)| {
            sqi::calculate_sqi_with(f64::from(m), f64::from(ph), f64::from(ec), &cfg.sqi_config)
                .ok()
        });

    let predicted_risks = pred_moisture
        .map(|m| {
            anomaly::evaluate_risks_with(
                &RiskInputs {
                    mean_moisture: m,
                    mean_ph: pred_ph,
                    mean_ec: pred_ec,
                },
                confidence,
                &cfg.risk_config,
            )
        })
        .unwrap_or_default();

    let dominant_risk = predicted_risks
        .iter()
        .max_by(|a, b| a.score.total_cmp(&b.score))
        .cloned();

    let target_ts = reference_ts
        + Duration::milliseconds((f64::from(horizon_hours) * 3_600_000.0).round() as i64);

    HorizonSoilStatus {
        horizon_hours,
        target_ts,
        parameters,
        predicted_sqi,
        predicted_risks,
        dominant_risk,
        confidence,
    }
}

/// Menjalankan prakiraan kondisi tanah multi-horizon dengan daftar horizon dan konfigurasi kustom.
pub fn forecast_soil_with(
    window: &ReadingWindow,
    horizons_hours: &[f32],
    cfg: &ForecastConfig,
) -> Result<SoilForecastReport> {
    validate_config(cfg)?;
    validate_horizons(horizons_hours)?;

    let moisture_series = ordered_finite_series(window, Parameter::Moisture);
    if moisture_series.is_empty() {
        return Err(SoilError::EmptyDataset);
    }

    let sample_count = moisture_series.len();
    let reference_ts = moisture_series
        .last()
        .map(|(ts, _)| *ts)
        .unwrap_or(window.to);
    let base_confidence = quality_weighted_confidence(window);

    let summaries: Vec<ParameterSummary> = FORECAST_PARAMETERS
        .iter()
        .filter_map(|&param| summarize_parameter(window, param, cfg))
        .collect();

    if summaries.is_empty() {
        return Ok(SoilForecastReport {
            reference_ts,
            sample_count,
            horizons: Vec::new(),
            threshold_etas: Vec::new(),
        });
    }

    let moisture_summary = summaries
        .iter()
        .find(|s| s.parameter == Parameter::Moisture);
    let threshold_etas = compute_moisture_etas(moisture_summary, cfg);

    let horizons: Vec<HorizonSoilStatus> = horizons_hours
        .iter()
        .map(|&horizon_hours| {
            build_horizon_status(
                &summaries,
                horizon_hours,
                reference_ts,
                base_confidence,
                cfg,
            )
        })
        .collect();

    Ok(SoilForecastReport {
        reference_ts,
        sample_count,
        horizons,
        threshold_etas,
    })
}

/// Menjalankan prakiraan kondisi tanah untuk horizon bawaan (`+3j`, `+6j`, `+12j`, `+24j`).
pub fn forecast_soil(window: &ReadingWindow) -> Result<SoilForecastReport> {
    forecast_soil_with(window, &DEFAULT_HORIZONS_HOURS, &ForecastConfig::default())
}

#[cfg(test)]
#[path = "forecast_tests.rs"]
mod tests;
