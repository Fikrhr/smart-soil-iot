//! Pipeline fungsional imutabel:
//! `RawReading -> Validate Finite -> Calibrate -> Quality Check -> Filter -> SoilReading`.
//!
//! Seluruh fungsi pada modul ini bersifat *pure* dan imutabel (tanpa `mut`).

use soil_contracts::reading::NutrientCategory;
use soil_contracts::{
    ContractError, Parameter, PlotId, QualityFlag, RawReading, Result, SoilReading,
};

use crate::calibration::{CalibratedValues, Calibration, RecalibrationConfig};
use crate::filter::{apply_filter, FilterMethod};
use crate::outlier::{assess_quality, OutlierConfig};

/// Batas atas zona `TooLittle` pada klasifikasi 3 tertil sama lebar (`100 / 3 ≈ 33.33%`).
///
/// Merupakan invers langsung dari pemetaan 3 kategori sensor NPK serial pada
/// `firmware/src/sensors/npk.rs` (`too_little: 0..100`, dibagi `3.0`).
const NPK_LOW_UPPER_BOUND: f32 = 100.0 / 3.0;

/// Batas atas zona `Ideal` pada klasifikasi 3 tertil sama lebar (`200 / 3 ≈ 66.67%`).
///
/// Merupakan invers langsung dari pemetaan kategori `ideal` (`100..200`, dibagi `3.0`)
/// dan batas bawah `too_much` (`200..300`, dibagi `3.0`).
const NPK_IDEAL_UPPER_BOUND: f32 = 200.0 / 3.0;

/// Faktor konversi satuan waktu SI baku: `1 detik = 1000 milidetik`
/// (BIPM, *SI Brochure*, 9th ed., 2019).
const MILLIS_PER_SECOND: f32 = 1_000.0;

/// Konfigurasi pipeline akuisisi dan validasi Modul 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineConfig {
    /// Ukuran *rolling window* riwayat per perangkat.
    ///
    /// Bawaan `10` sampel dipilih agar `window_size >= stuck_min_samples` (`8` pada
    /// `OutlierConfig::default()`), dan dengan siklus ESP32 13 detik (`10 s` ukur +
    /// `3 s` cooldown) mencakup sekitar ~2 menit pembacaan terbaru dengan beban memori konstan.
    pub window_size: usize,
    /// Metode peredaman noise (`Median`, `TrimmedMean`, atau `None`).
    pub filter_method: FilterMethod,
    /// Konfigurasi deteksi kualitas data dan outlier.
    pub outlier: OutlierConfig,
    /// Konfigurasi ambang drift untuk rekalibrasi otomatis.
    pub recalibration: RecalibrationConfig,
    /// Jumlah sampel awal yang ditandai `QualityFlag::Calibrating`.
    ///
    /// Bawaan `0` (langsung aktif) karena fase stabilisasi probe pH+DMS selama 10 detik
    /// sudah dijalankan di sisi firmware ESP32; dapat diset `> 0` untuk pemanasan tambahan.
    pub warmup_samples: usize,
}

impl Default for PipelineConfig {
    /// Mengembalikan konfigurasi pipeline bawaan (`window_size = 10`, `FilterMethod::Median`,
    /// `warmup_samples = 0`).
    fn default() -> Self {
        Self {
            window_size: 10,
            filter_method: FilterMethod::Median,
            outlier: OutlierConfig::default(),
            recalibration: RecalibrationConfig::default(),
            warmup_samples: 0,
        }
    }
}

/// State imutabel per perangkat sensor; setiap langkah mengembalikan salinan state baru.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceState {
    /// Profil kalibrasi aktif milik perangkat.
    pub calibration: Calibration,
    /// Riwayat pembacaan mentah terbatas hingga `window_size` elemen terbaru.
    pub raw_history: Vec<RawReading>,
    /// Riwayat pembacaan terkalibrasi yang lolos validasi fisik (`Good` / `Suspect`).
    pub calibrated_history: Vec<CalibratedValues>,
    /// Stempel waktu pembacaan terakhir (epoch milidetik) untuk menghitung `dt` *step check*.
    pub last_ts_millis: Option<i64>,
    /// Penanda manual apakah perangkat sedang dalam mode kalibrasi lapangan.
    pub calibrating: bool,
    /// Total pembacaan valid-finite yang pernah diterima perangkat sejak inisialisasi.
    pub samples_seen: usize,
}

impl DeviceState {
    /// Membuat state perangkat awal yang kosong dengan profil `calibration` tertentu.
    pub fn new(calibration: Calibration) -> Self {
        Self {
            calibration,
            raw_history: Vec::new(),
            calibrated_history: Vec::new(),
            last_ts_millis: None,
            calibrating: false,
            samples_seen: 0,
        }
    }

    /// Mengembalikan salinan `DeviceState` baru dengan kalibrasi diperbarui dan seluruh
    /// `calibrated_history` dihitung ulang secara murni dari `raw_history`.
    pub fn with_calibration(&self, calibration: Calibration) -> Self {
        let calibrated_history = self
            .raw_history
            .iter()
            .map(|raw| calibration.apply_all(raw))
            .collect();
        Self {
            calibration,
            calibrated_history,
            ..self.clone()
        }
    }

    /// Mengembalikan salinan `DeviceState` baru dengan status `calibrating` diperbarui.
    pub fn with_calibrating(&self, calibrating: bool) -> Self {
        Self {
            calibrating,
            ..self.clone()
        }
    }
}

impl Default for DeviceState {
    /// Membuat `DeviceState` awal menggunakan `Calibration::default()`.
    fn default() -> Self {
        Self::new(Calibration::default())
    }
}

/// Memvalidasi bahwa kelima nilai numerik pada `RawReading` bersifat finite (`!NaN`, `!inf`).
///
/// Dipakai bersama oleh `RangeValidator` dan `process_reading` agar aturan validasi
/// dasar tidak terduplikasi.
pub fn validate_finite(raw: &RawReading) -> Result<()> {
    let raw_values = [
        raw.moisture_raw,
        raw.temperature_raw,
        raw.npk_raw,
        raw.ph_raw,
        raw.ec_raw,
    ];
    if raw_values.iter().any(|v| !v.is_finite()) {
        Err(ContractError::Validation(
            "nilai sensor NaN atau tak hingga".into(),
        ))
    } else {
        Ok(())
    }
}

/// Mengklasifikasikan persentase indeks NPK komposit (`0.0..=100.0%`) menjadi tiga kategori
/// sama lebar (*equal-width tertiles*):
/// - `npk_pct < 100/3` (`~33.33%`) → `NutrientCategory::TooLittle`
/// - `100/3 <= npk_pct <= 200/3` (`~66.67%`) → `NutrientCategory::Ideal`
/// - `npk_pct > 200/3` → `NutrientCategory::TooMuch`
///
/// Pembagian tertil ini merupakan invers matematis dari normalisasi 3 kategori sensor NPK
/// serial pada `firmware/src/sensors/npk.rs`.
pub fn classify_npk(npk_pct: f32) -> NutrientCategory {
    if npk_pct < NPK_LOW_UPPER_BOUND {
        NutrientCategory::TooLittle
    } else if npk_pct <= NPK_IDEAL_UPPER_BOUND {
        NutrientCategory::Ideal
    } else {
        NutrientCategory::TooMuch
    }
}

/// Menambahkan satu elemen baru ke akhir irisan sambil menjaga panjang maksimum `max_len`
/// secara imutabel (FIFO *sliding window*).
fn append_bounded<T: Clone>(items: &[T], next: T, max_len: usize) -> Vec<T> {
    if max_len == 0 {
        return Vec::new();
    }
    let skip = (items.len() + 1).saturating_sub(max_len);
    items
        .iter()
        .skip(skip)
        .cloned()
        .chain(core::iter::once(next))
        .collect()
}

/// Menerapkan metode peredam noise (`FilterMethod`) secara independen pada masing-masing
/// dari lima parameter menggunakan riwayat terkalibrasi ditambah sampel saat ini.
fn filter_calibrated(
    history: &[CalibratedValues],
    current: CalibratedValues,
    method: FilterMethod,
) -> CalibratedValues {
    let smooth = |param: Parameter| {
        let series: Vec<f32> = history
            .iter()
            .map(|c| c.value(param))
            .chain(core::iter::once(current.value(param)))
            .collect();
        apply_filter(&series, method).unwrap_or_else(|| current.value(param))
    };

    CalibratedValues {
        moisture: smooth(Parameter::Moisture),
        temperature: smooth(Parameter::Temperature),
        npk: smooth(Parameter::Npk),
        ph: smooth(Parameter::Ph),
        ec: smooth(Parameter::Ec),
    }
}

/// Menghitung selisih waktu positif dalam detik antara stempel waktu sebelumnya dan saat ini.
fn compute_dt_secs(last_ts_millis: Option<i64>, current_ts_ms: i64) -> Option<f32> {
    last_ts_millis.and_then(|prev_ms| {
        let delta_ms = current_ts_ms - prev_ms;
        (delta_ms > 0).then_some(delta_ms as f32 / MILLIS_PER_SECOND)
    })
}

/// Menentukan `QualityFlag` berdasarkan mode kalibrasi/warmup perangkat atau hasil `assess_quality`.
fn evaluate_quality(
    state: &DeviceState,
    calibrated: &CalibratedValues,
    prev_dt_secs: Option<f32>,
    config: &PipelineConfig,
) -> QualityFlag {
    if state.calibrating || state.samples_seen < config.warmup_samples {
        QualityFlag::Calibrating
    } else {
        assess_quality(
            calibrated,
            &state.calibrated_history,
            prev_dt_secs,
            &config.outlier,
        )
        .0
    }
}

/// Merakit struct kontrak `SoilReading` dari hasil kalibrasi/filter dan flag kualitas.
fn build_soil_reading(
    raw: &RawReading,
    plot_id: PlotId,
    output: CalibratedValues,
    quality: QualityFlag,
) -> SoilReading {
    SoilReading {
        device_id: raw.device_id,
        plot_id,
        ts: raw.ts,
        moisture_pct: output.moisture,
        temperature_c: output.temperature,
        npk_pct: output.npk,
        npk_category: classify_npk(output.npk),
        ph: output.ph,
        ec_ms_cm: output.ec,
        quality,
    }
}

/// Transisi fungsional murni untuk memproses satu `RawReading` menjadi pasangan
/// `(DeviceStateBaru, SoilReading)`.
///
/// Tahapan komposisi:
/// 1. `validate_finite`: menolak nilai `NaN` atau tak hingga.
/// 2. `Calibration::apply_all`: mengonversi nilai mentah ke satuan kontrak.
/// 3. `compute_dt_secs` & `evaluate_quality`: menilai flag kualitas (`Good`/`Suspect`/`Bad`/`Calibrating`).
/// 4. `filter_calibrated` & `append_bounded`: meredam noise dan memperbarui jendela riwayat
///    (pembacaan `Bad` tidak dimasukkan ke riwayat agar tidak meracuni jendela berikutnya).
/// 5. `build_soil_reading`: menghasilkan keluaran kontrak `SoilReading` beserta state baru.
pub fn process_reading(
    state: &DeviceState,
    raw: &RawReading,
    plot_id: PlotId,
    config: &PipelineConfig,
) -> Result<(DeviceState, SoilReading)> {
    validate_finite(raw)?;

    let calibrated = state.calibration.apply_all(raw);
    let current_ts_ms = raw.ts.timestamp_millis();
    let prev_dt_secs = compute_dt_secs(state.last_ts_millis, current_ts_ms);
    let quality = evaluate_quality(state, &calibrated, prev_dt_secs, config);

    let (output, next_raw_history, next_cal_history) = match quality {
        QualityFlag::Bad => (
            calibrated,
            state.raw_history.clone(),
            state.calibrated_history.clone(),
        ),
        _ => (
            filter_calibrated(&state.calibrated_history, calibrated, config.filter_method),
            append_bounded(&state.raw_history, raw.clone(), config.window_size),
            append_bounded(&state.calibrated_history, calibrated, config.window_size),
        ),
    };

    let reading = build_soil_reading(raw, plot_id, output, quality);
    let next_state = DeviceState {
        calibration: state.calibration,
        raw_history: next_raw_history,
        calibrated_history: next_cal_history,
        last_ts_millis: Some(current_ts_ms),
        calibrating: state.calibrating,
        samples_seen: state.samples_seen.saturating_add(1),
    };

    Ok((next_state, reading))
}

/// Memproses deretan pembacaan secara fungsional murni memakai `try_fold` tanpa mutasi.
///
/// Mengembalikan pasangan `(state_akhir, daftar_reading)` atau menghentikan aliran pada
/// kesalahan validasi pertama.
pub fn validate_stream(
    initial_state: DeviceState,
    readings: &[RawReading],
    plot_id: PlotId,
    config: &PipelineConfig,
) -> Result<(DeviceState, Vec<SoilReading>)> {
    readings
        .iter()
        .try_fold((initial_state, Vec::new()), |(state, outputs), raw| {
            let (next_state, reading) = process_reading(&state, raw, plot_id, config)?;
            let next_outputs: Vec<SoilReading> = outputs
                .into_iter()
                .chain(core::iter::once(reading))
                .collect();
            Ok((next_state, next_outputs))
        })
}
