//! Kalibrasi linear, kalibrasi 2-titik, deteksi drift, dan rekalibrasi otomatis imutabel.
//!
//! Seluruh fungsi pada modul ini bersifat *pure* dan tidak memutasi konfigurasi kalibrasi
//! lama; setiap pembaruan mengembalikan salinan `Calibration` baru.

use soil_contracts::{ContractError, Parameter, RawReading, Result};

use crate::filter::median;

/// Model kalibrasi linear satu parameter sensor dengan persamaan:
/// `nilai_terkalibrasi = raw * gain + offset`.
///
/// Digunakan untuk koreksi skala (*gain*) dan pergeseran nol (*offset*) pada
/// pembacaan sensor analog maupun digital.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Linear {
    /// Faktor pengali kemiringan (*slope*) terhadap nilai mentah sensor.
    pub gain: f32,
    /// Pergeseran konstanta (*intercept*) dalam satuan target.
    pub offset: f32,
}

impl Linear {
    /// Kalibrasi identitas (`gain = 1.0`, `offset = 0.0`) yang meneruskan nilai apa adanya.
    pub const IDENTITY: Linear = Linear {
        gain: 1.0,
        offset: 0.0,
    };

    /// Menerapkan transformasi kalibrasi linear `raw * gain + offset` pada satu sampel mentah.
    pub fn apply(self, raw: f32) -> f32 {
        raw * self.gain + self.offset
    }

    /// Membentuk model kalibrasi linear dari dua titik referensi standar
    /// (misalnya larutan buffer pH 4.0 dan pH 7.0, atau titik kering dan jenuh air SEN0308).
    ///
    /// Rumus regresi linear dua titik:
    /// - `gain = (ref_high - ref_low) / (raw_high - raw_low)`
    /// - `offset = ref_low - gain * raw_low`
    ///
    /// Mengembalikan `Err` jika ada input non-finite atau kedua titik `raw` identik.
    pub fn from_two_points(
        raw_low: f32,
        ref_low: f32,
        raw_high: f32,
        ref_high: f32,
    ) -> Result<Self> {
        let inputs = [raw_low, ref_low, raw_high, ref_high];
        if inputs.iter().any(|v| !v.is_finite()) {
            return Err(ContractError::Validation(
                "titik kalibrasi harus berupa angka finite".into(),
            ));
        }

        let raw_span = raw_high - raw_low;
        if raw_span.abs() <= f32::EPSILON {
            return Err(ContractError::Validation(
                "dua titik raw kalibrasi tidak boleh identik".into(),
            ));
        }

        let gain = (ref_high - ref_low) / raw_span;
        let offset = ref_low - gain * raw_low;
        Ok(Self { gain, offset })
    }

    /// Mengembalikan salinan `Linear` baru dengan `offset` digeser sebesar `delta` (imutabel).
    pub fn with_offset_delta(self, delta: f32) -> Self {
        Self {
            gain: self.gain,
            offset: self.offset + delta,
        }
    }
}

/// Kumpulan lima nilai parameter tanah yang telah dikalibrasi ke satuan kontrak `soil_contracts`.
///
/// Catatan batasan perangkat keras NPK:
/// Sensor NPK serial 3-kabel (`*kode,nilai#`) yang digunakan pada node ESP32 hanya
/// menghasilkan **satu indeks kesuburan komposit** (`0..=100%`), bukan kadar Nitrogen (N),
/// Fosfor (P), dan Kalium (K) secara terpisah dalam mg/kg. Representasi satu field `npk`
/// selaras dengan kontrak lintas modul `soil_contracts::Parameter::Npk`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalibratedValues {
    /// Kelembapan tanah dalam persen (`% VWC`).
    pub moisture: f32,
    /// Suhu tanah dalam derajat Celsius (`°C`).
    pub temperature: f32,
    /// Indeks kesuburan NPK komposit dalam persen (`0.0..=100.0%`).
    pub npk: f32,
    /// Derajat keasaman tanah pada skala pH (`0.0..=14.0`).
    pub ph: f32,
    /// Konduktivitas listrik tanah (*Electrical Conductivity*) dalam `mS/cm`.
    pub ec: f32,
}

impl CalibratedValues {
    /// Mengambil satu nilai terkalibrasi berdasarkan varian `Parameter`.
    ///
    /// Dipakai oleh pipeline validasi dan filter agar kelima parameter dapat diproses
    /// secara seragam menggunakan iterator fungsional. `Parameter::Npk` memetakan indeks
    /// komposit satu saluran sesuai sensor NPK serial dan kontrak `soil_contracts`.
    pub fn value(self, param: Parameter) -> f32 {
        match param {
            Parameter::Moisture => self.moisture,
            Parameter::Temperature => self.temperature,
            Parameter::Npk => self.npk,
            Parameter::Ph => self.ph,
            Parameter::Ec => self.ec,
        }
    }
}

/// Mengambil nilai mentah satu parameter dari `RawReading` secara murni.
///
/// `Parameter::Npk` membaca field tunggal `npk_raw` sesuai format keluaran indeks
/// komposit sensor NPK serial dan kontrak `soil_contracts::RawReading`.
pub fn raw_value_of(raw: &RawReading, param: Parameter) -> f32 {
    match param {
        Parameter::Moisture => raw.moisture_raw,
        Parameter::Temperature => raw.temperature_raw,
        Parameter::Npk => raw.npk_raw,
        Parameter::Ph => raw.ph_raw,
        Parameter::Ec => raw.ec_raw,
    }
}

/// Profil kalibrasi linear lengkap untuk seluruh parameter tanah Modul 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Calibration {
    /// Parameter kalibrasi linear kelembapan tanah (`SEN0308`).
    pub moisture: Linear,
    /// Parameter kalibrasi linear suhu tanah (`DS18B20`).
    pub temperature: Linear,
    /// Parameter kalibrasi linear indeks kesuburan NPK komposit (sensor NPK serial).
    pub npk: Linear,
    /// Parameter kalibrasi linear pH tanah (probe pH + modul DMS).
    pub ph: Linear,
    /// Parameter kalibrasi linear konduktivitas listrik EC (`Gravity TDS/EC SEN0244`).
    pub ec: Linear,
}

impl Default for Calibration {
    /// Mengembalikan profil kalibrasi identitas (`gain = 1.0`, `offset = 0.0`) untuk seluruh
    /// parameter.
    ///
    /// Digunakan sebagai bawaan ketika payload dari firmware ESP32 terbaru sudah dikonversi
    /// di sisi edge ke satuan kontrak (`moisture_pct`, `temperature_c`, `npk_pct`, `ph`, `ec_ms_cm`).
    fn default() -> Self {
        Self {
            moisture: Linear::IDENTITY,
            temperature: Linear::IDENTITY,
            npk: Linear::IDENTITY,
            ph: Linear::IDENTITY,
            ec: Linear::IDENTITY,
        }
    }
}

impl Calibration {
    /// Preset konversi satuan untuk payload gateway ESP32 format *legacy* yang masih mengirim
    /// indeks NPK rentang `0..=300` dan EC dalam satuan `µS/cm`.
    ///
    /// Dasar konstanta konversi:
    /// - `npk.gain = 1.0 / 3.0`: normalisasi linear (*min-max scaling*) dari indeks komposit
    ///   3 kategori sensor NPK serial (`too_little: 0..100`, `ideal: 100..200`, `too_much: 200..300`,
    ///   total rentang `0..300`) ke skala kontrak `0..=100%` (`y = x / 300 * 100 = x / 3.0`).
    /// - `ec.gain = 0.001`: konversi satuan SI baku dari mikrosiemens per sentimeter (`µS/cm`)
    ///   ke milisiemens per sentimeter (`mS/cm`), yakni `1 mS/cm = 1000 µS/cm`
    ///   (Referensi: BIPM, *SI Brochure*, 9th ed., 2019; `docs/module-contracts.md`).
    ///
    /// Catatan: Firmware ESP32 versi terbaru (`firmware/src/protocol.rs`) sudah mengirim
    /// `npk_pct` (`0..100%`) dan `ec_ms_cm` (`mS/cm`), sehingga gunakan `Calibration::default()`
    /// untuk firmware terbaru agar tidak terjadi pembagian ganda.
    pub fn esp32_gateway_default() -> Self {
        Self {
            npk: Linear {
                gain: 1.0 / 3.0,
                offset: 0.0,
            },
            ec: Linear {
                gain: 0.001,
                offset: 0.0,
            },
            // moisture, temperature, dan ph memakai Linear::IDENTITY (gain = 1.0, offset = 0.0)
            // karena satuannya sudah sesuai kontrak.
            ..Self::default()
        }
    }

    /// Menerapkan seluruh kurva kalibrasi linear pada satu `RawReading` secara murni.
    pub fn apply_all(&self, raw: &RawReading) -> CalibratedValues {
        CalibratedValues {
            moisture: self.moisture.apply(raw.moisture_raw),
            temperature: self.temperature.apply(raw.temperature_raw),
            npk: self.npk.apply(raw.npk_raw),
            ph: self.ph.apply(raw.ph_raw),
            ec: self.ec.apply(raw.ec_raw),
        }
    }

    /// Mengambil model `Linear` milik satu parameter sensor.
    pub fn get(&self, param: Parameter) -> Linear {
        match param {
            Parameter::Moisture => self.moisture,
            Parameter::Temperature => self.temperature,
            Parameter::Npk => self.npk,
            Parameter::Ph => self.ph,
            Parameter::Ec => self.ec,
        }
    }

    /// Mengembalikan salinan `Calibration` baru dengan satu parameter diperbarui (imutabel).
    pub fn with_parameter(&self, param: Parameter, linear: Linear) -> Self {
        match param {
            Parameter::Moisture => Self {
                moisture: linear,
                ..*self
            },
            Parameter::Temperature => Self {
                temperature: linear,
                ..*self
            },
            Parameter::Npk => Self {
                npk: linear,
                ..*self
            },
            Parameter::Ph => Self {
                ph: linear,
                ..*self
            },
            Parameter::Ec => Self {
                ec: linear,
                ..*self
            },
        }
    }
}

/// Titik ukur referensi standar (misalnya larutan buffer pH 4.0/7.0 atau alat ukur pembanding).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReferenceMeasurement {
    /// Parameter sensor yang sedang diuji terhadap referensi.
    pub parameter: Parameter,
    /// Nilai sebenarnya (*ground truth*) dari standar referensi dalam satuan kontrak.
    pub expected_value: f32,
    /// Nilai mentah rata-rata/median yang terbaca sensor pada kondisi referensi tersebut.
    pub measured_raw: f32,
}

/// Konfigurasi ambang *drift* dan faktor redaman untuk rekalibrasi offset otomatis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecalibrationConfig {
    /// Ambang deviasi kelembapan (`% VWC`) sebelum rekalibrasi offset dipicu.
    pub moisture_drift_tolerance: f32,
    /// Ambang deviasi suhu (`°C`) sebelum rekalibrasi offset dipicu.
    pub temperature_drift_tolerance: f32,
    /// Ambang deviasi indeks NPK komposit (`%`) sebelum rekalibrasi offset dipicu.
    pub npk_drift_tolerance: f32,
    /// Ambang deviasi pH (unit pH) sebelum rekalibrasi offset dipicu.
    pub ph_drift_tolerance: f32,
    /// Ambang deviasi konduktivitas listrik (`mS/cm`) sebelum rekalibrasi offset dipicu.
    pub ec_drift_tolerance: f32,
    /// Bobot koreksi offset `0.0..=1.0` agar koreksi bertahap tidak melonjak ekstrem.
    pub smoothing_factor: f32,
}

impl Default for RecalibrationConfig {
    /// Mengembalikan ambang toleransi *drift* bawaan berdasarkan margin akurasi masing-masing
    /// sensor agar fluktuasi noise normal tidak memicu rekalibrasi palsu:
    ///
    /// - `moisture_drift_tolerance = 5.0` (%): batas toleransi tipikal kalibrasi sensor
    ///   kapasitif tanah organik/gambut kelas low-cost (`DFRobot SEN0308`, galat tipikal ±3–5%).
    /// - `temperature_drift_tolerance = 1.0` (°C): `2x` batas akurasi resmi **Datasheet DS18B20**
    ///   (Maxim Integrated / Analog Devices: ±0.5 °C pada rentang -10 °C s.d. +85 °C).
    /// - `npk_drift_tolerance = 5.0` (%): histeresis 5% dari skala penuh `0..100%` indeks NPK
    ///   komposit sensor serial.
    /// - `ph_drift_tolerance = 0.3` (pH): toleransi drift lapangan tipikal probe elektroda pH
    ///   tanah analog + modul DMS sebelum perlu rekalibrasi buffer pH 4.0/7.0.
    /// - `ec_drift_tolerance = 0.2` (mS/cm): selaras dengan akurasi **Datasheet DFRobot Gravity
    ///   TDS/EC SEN0244** (±10% *Full Scale* pada 0–1000 ppm ≈ 0–2.0 mS/cm pada 25 °C → ±0.2 mS/cm).
    /// - `smoothing_factor = 1.0`: menerapkan 100% koreksi offset saat referensi terverifikasi.
    fn default() -> Self {
        Self {
            moisture_drift_tolerance: 5.0,
            temperature_drift_tolerance: 1.0,
            npk_drift_tolerance: 5.0,
            ph_drift_tolerance: 0.3,
            ec_drift_tolerance: 0.2,
            smoothing_factor: 1.0,
        }
    }
}

impl RecalibrationConfig {
    /// Mengambil ambang toleransi *drift* untuk satu `Parameter` tertentu.
    pub fn tolerance_for(&self, param: Parameter) -> f32 {
        match param {
            Parameter::Moisture => self.moisture_drift_tolerance,
            Parameter::Temperature => self.temperature_drift_tolerance,
            Parameter::Npk => self.npk_drift_tolerance,
            Parameter::Ph => self.ph_drift_tolerance,
            Parameter::Ec => self.ec_drift_tolerance,
        }
    }
}

/// Laporan hasil evaluasi *drift* dan status pembaruan kalibrasi satu parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriftReport {
    /// Parameter yang dievaluasi.
    pub parameter: Parameter,
    /// Selisih `expected_value - predicted_value` sebelum koreksi diterapkan.
    pub drift: f32,
    /// `true` apabila `|drift|` melampaui toleransi sehingga offset diperbarui.
    pub recalibrated: bool,
    /// Model `Linear` aktif setelah evaluasi (baru jika direkalibrasi, lama jika tidak).
    pub updated_linear: Linear,
}

/// Memperbarui kalibrasi satu parameter memakai dua titik referensi tanpa memutasi profil lama.
pub fn recalibrate_two_point(
    current: &Calibration,
    param: Parameter,
    low_point: (f32, f32),
    high_point: (f32, f32),
) -> Result<Calibration> {
    let linear = Linear::from_two_points(low_point.0, low_point.1, high_point.0, high_point.1)?;
    Ok(current.with_parameter(param, linear))
}

/// Mendeteksi *drift* terhadap satu pengukuran referensi dan mengoreksi offset secara imutabel
/// jika `|drift|` melampaui ambang toleransi pada `config`.
///
/// Persamaan koreksi:
/// `offset_baru = offset_lama + (expected_value - predicted) * clamp(smoothing_factor, 0.0, 1.0)`.
pub fn recalibrate_from_reference(
    current: &Calibration,
    reference: ReferenceMeasurement,
    config: &RecalibrationConfig,
) -> Result<(Calibration, DriftReport)> {
    if !reference.expected_value.is_finite() || !reference.measured_raw.is_finite() {
        return Err(ContractError::Validation(
            "nilai referensi kalibrasi harus finite".into(),
        ));
    }

    let linear = current.get(reference.parameter);
    let predicted = linear.apply(reference.measured_raw);
    let drift = reference.expected_value - predicted;
    let tolerance = config.tolerance_for(reference.parameter);

    if drift.abs() > tolerance {
        let factor = config.smoothing_factor.clamp(0.0, 1.0);
        let updated = linear.with_offset_delta(drift * factor);
        let next_cal = current.with_parameter(reference.parameter, updated);
        Ok((
            next_cal,
            DriftReport {
                parameter: reference.parameter,
                drift,
                recalibrated: true,
                updated_linear: updated,
            },
        ))
    } else {
        Ok((
            *current,
            DriftReport {
                parameter: reference.parameter,
                drift,
                recalibrated: false,
                updated_linear: linear,
            },
        ))
    }
}

/// Rekalibrasi otomatis berbasis median jendela pembacaan mentah terhadap baseline referensi.
///
/// Menggunakan `filter::median` agar satu sampel *spike* di dalam `raw_window` tidak merusak
/// estimasi baseline mentah sebelum dikoreksi lewat `recalibrate_from_reference`.
pub fn auto_recalibrate_baseline(
    current: &Calibration,
    param: Parameter,
    raw_window: &[RawReading],
    expected_baseline: f32,
    config: &RecalibrationConfig,
) -> Result<(Calibration, DriftReport)> {
    let samples: Vec<f32> = raw_window.iter().map(|r| raw_value_of(r, param)).collect();
    let median_raw = median(&samples).ok_or_else(|| {
        ContractError::Validation("jendela sampel kosong untuk rekalibrasi otomatis".into())
    })?;

    recalibrate_from_reference(
        current,
        ReferenceMeasurement {
            parameter: param,
            expected_value: expected_baseline,
            measured_raw: median_raw,
        },
        config,
    )
}
