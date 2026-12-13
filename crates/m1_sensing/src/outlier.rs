//! Validasi rentang fisik (*Gross Range Check*) dan deteksi anomali kualitas data sensor
//! berbasis standar *Quality Control* lingkungan (**WMO-No. 8** & **ISMN / Dorigo et al., 2013**):
//! 1. **Gross Range Check** (`PhysicalBounds`) → `QualityFlag::Bad`
//! 2. **Step / Rate-of-Change Check** (`is_rate_spike`) → `QualityFlag::Suspect`
//! 3. **Persistence / Stuck Sensor Check** (`is_stuck_sensor`) → `QualityFlag::Suspect`
//!
//! Seluruh fungsi pada modul ini bersifat *pure* dan imutabel (tanpa `mut`).
//! Deteksi anomali statistik berbasis distribusi (seperti MAD / Z-score) diserahkan ke Modul 4.

use soil_contracts::{Parameter, QualityFlag};

use crate::calibration::CalibratedValues;

/// Daftar lengkap kelima parameter tanah pada kontrak Modul 1 untuk iterasi fungsional.
const ALL_PARAMETERS: [Parameter; 5] = [
    Parameter::Moisture,
    Parameter::Temperature,
    Parameter::Npk,
    Parameter::Ph,
    Parameter::Ec,
];

/// Rentang fisik inklusif `[min, max]` untuk satu parameter sensor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicalRange {
    /// Batas bawah fisik inklusif.
    pub min: f32,
    /// Batas atas fisik inklusif.
    pub max: f32,
}

impl PhysicalRange {
    /// Membentuk rentang fisik inklusif baru `[min, max]`.
    pub const fn new(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    /// Memeriksa apakah `value` berada di dalam rentang inklusif `[min, max]`.
    pub fn contains(self, value: f32) -> bool {
        (self.min..=self.max).contains(&value)
    }
}

/// Batas fisik tunggal (*Gross Range Check*) untuk kelima parameter sensor Modul 1.
///
/// Nilai di luar rentang ini dianggap tidak mungkin secara fisik/sensor sehingga
/// ditandai `QualityFlag::Bad` (WMO-No. 8; Dorigo et al., 2013). Penilaian kecocokan
/// agronomis spesifik gambut/tanaman berada di Modul 4 dan Modul 5.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicalBounds {
    /// Batas fisik kelembapan tanah (`% VWC`).
    pub moisture: PhysicalRange,
    /// Batas fisik suhu tanah (`°C`).
    pub temperature: PhysicalRange,
    /// Batas fisik indeks kesuburan NPK komposit (`%`).
    pub npk: PhysicalRange,
    /// Batas fisik derajat keasaman tanah (skala pH).
    pub ph: PhysicalRange,
    /// Batas fisik konduktivitas listrik tanah (`mS/cm`).
    pub ec: PhysicalRange,
}

impl Default for PhysicalBounds {
    /// Mengembalikan batas fisik tunggal bawaan yang konsisten untuk validasi M1:
    ///
    /// - `moisture`: `0.0..=100.0` % VWC — batas fisik kadar air dari kering mutlak hingga
    ///   saturasi penuh (Dorigo et al., 2013, *ISMN Quality Control*).
    /// - `temperature`: `-10.0..=85.0` °C — rentang akurasi terjamin ±0.5 °C pada
    ///   **Datasheet DS18B20** (Maxim Integrated / Analog Devices).
    /// - `npk`: `0.0..=100.0` % — rentang normalisasi skala indeks NPK komposit kontrak.
    /// - `ph`: `0.0..=14.0` — rentang skala pH standar Sorensen untuk larutan berair/tanah.
    /// - `ec`: `0.0..=20.0` mS/cm — rentang kewajaran fisik konduktivitas listrik tanah
    ///   dari gambut non-salin hingga tanah sangat salin (WMO-No. 8 / klasifikasi salinitas FAO).
    fn default() -> Self {
        Self {
            moisture: PhysicalRange::new(0.0, 100.0),
            temperature: PhysicalRange::new(-10.0, 85.0),
            npk: PhysicalRange::new(0.0, 100.0),
            ph: PhysicalRange::new(0.0, 14.0),
            ec: PhysicalRange::new(0.0, 20.0),
        }
    }
}

impl PhysicalBounds {
    /// Mengambil `PhysicalRange` milik satu `Parameter` secara dinamis.
    ///
    /// Method ini memungkinkan `assess_quality` mengiterasi seluruh `ALL_PARAMETERS`
    /// secara fungsional tanpa mengulang lima blok pencabangan `if`. `Parameter::Npk`
    /// memetakan batas indeks komposit tunggal sesuai sensor NPK serial dan `soil_contracts`.
    pub fn range_for(&self, param: Parameter) -> PhysicalRange {
        match param {
            Parameter::Moisture => self.moisture,
            Parameter::Temperature => self.temperature,
            Parameter::Npk => self.npk,
            Parameter::Ph => self.ph,
            Parameter::Ec => self.ec,
        }
    }
}

/// Batas laju perubahan maksimum per menit (*Step Check / Temporal Consistency*) sebelum
/// lonjakan antar-pembacaan beruntun ditandai `QualityFlag::Suspect`.
///
/// Referensi metodologi:
/// - **WMO-No. 8** (*Guide to Instruments and Methods of Observation*) — *Step Check*
///   untuk mendeteksi lompatan tak wajar akibat gangguan listrik atau kontak probe.
/// - **Dorigo et al. (2013)**, *Vadose Zone Journal*, 12(3) — deteksi *spike/step*
///   berbasis laju perubahan waktu untuk deret waktu sensor tanah in-situ.
///
/// Nilai numerik ambang bersifat konfigurabel per lokasi (*site-specific plausibility limits*)
/// karena dinamika tanah gambut basah memiliki inersia termal dan kimia yang tinggi.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateLimits {
    /// Laju perubahan maksimum kelembapan tanah (`% VWC / menit`).
    pub moisture_per_min: f32,
    /// Laju perubahan maksimum suhu tanah (`°C / menit`).
    pub temperature_per_min: f32,
    /// Laju perubahan maksimum indeks NPK komposit (`% / menit`).
    pub npk_per_min: f32,
    /// Laju perubahan maksimum pH tanah (`unit pH / menit`).
    pub ph_per_min: f32,
    /// Laju perubahan maksimum konduktivitas listrik (`mS/cm / menit`).
    pub ec_per_min: f32,
}

impl Default for RateLimits {
    /// Mengembalikan batas atas konservatif laju perubahan fisik per menit:
    ///
    /// - `moisture_per_min = 30.0` %/mnt: lonjakan >30% dalam 1 menit mengindikasikan
    ///   gangguan kontak probe atau *electrical glitch* (infiltrasi alami jauh lebih lambat).
    /// - `temperature_per_min = 6.0` °C/mnt: kapasitas panas air/gambut tinggi sehingga
    ///   suhu tanah alami tidak melonjak >6 °C dalam 1 menit.
    /// - `npk_per_min = 30.0` %/mnt: batas laju konservatif indeks kesuburan komposit.
    /// - `ph_per_min = 2.0` pH/mnt: perubahan >2 unit pH dalam 1 menit menandakan probe
    ///   tercabut, tidak stabil, atau gangguan DMS.
    /// - `ec_per_min = 3.0` mS/cm/mnt: perubahan >3 mS/cm per menit di luar kewajaran
    ///   difusi ion alami pada tanah gambut.
    fn default() -> Self {
        Self {
            moisture_per_min: 30.0,
            temperature_per_min: 6.0,
            npk_per_min: 30.0,
            ph_per_min: 2.0,
            ec_per_min: 3.0,
        }
    }
}

impl RateLimits {
    /// Mengambil batas laju perubahan per menit untuk satu `Parameter` tertentu.
    pub fn limit_for(&self, param: Parameter) -> f32 {
        match param {
            Parameter::Moisture => self.moisture_per_min,
            Parameter::Temperature => self.temperature_per_min,
            Parameter::Npk => self.npk_per_min,
            Parameter::Ph => self.ph_per_min,
            Parameter::Ec => self.ec_per_min,
        }
    }
}

/// Konfigurasi detektor kualitas data dan outlier untuk modul validasi M1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutlierConfig {
    /// Batas rentang fisik (*Gross Range Check*).
    pub bounds: PhysicalBounds,
    /// Batas laju perubahan maksimum (*Step Check*).
    pub rate_limits: RateLimits,
    /// Jumlah pembacaan identik beruntun minimum sebelum ditandai sensor macet
    /// (*Persistence / Flat-line Check*, WMO-No. 8).
    pub stuck_min_samples: usize,
    /// Toleransi selisih absolut untuk menganggap dua pembacaan identik pada cek sensor macet.
    pub stuck_epsilon: f32,
}

impl Default for OutlierConfig {
    /// Mengembalikan konfigurasi QC bawaan M1 (`stuck_min_samples = 8` sesuai jendela
    /// default 10 sampel, `stuck_epsilon = 1e-4` untuk toleransi pembulatan `f32`).
    fn default() -> Self {
        Self {
            bounds: PhysicalBounds::default(),
            rate_limits: RateLimits::default(),
            stuck_min_samples: 8,
            stuck_epsilon: 1e-4,
        }
    }
}

/// Alasan terstruktur mengapa suatu pembacaan ditandai `QualityFlag::Bad` atau `Suspect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnomalyReason {
    /// Nilai berada di luar batas fisik sensor/domain (`QualityFlag::Bad`).
    OutOfPhysicalRange(Parameter),
    /// Laju perubahan antar-siklus melampaui `RateLimits` (`QualityFlag::Suspect`).
    RateSpike(Parameter),
    /// Nilai sensor konstan identik beruntun melampaui `stuck_min_samples` (`QualityFlag::Suspect`).
    StuckSensor(Parameter),
}

/// Mendeteksi lonjakan ekstrem antar-siklus berdasarkan laju perubahan per menit (*Step Check*).
///
/// Rumus: `rate_per_min = |current - prev| / (dt_secs / 60.0)`.
/// Mengembalikan `true` jika `rate_per_min > max_delta_per_min` untuk `dt_secs >= 1.0`.
///
/// Referensi: WMO-No. 8 (*Step Check*) dan Dorigo et al. (2013).
pub fn is_rate_spike(prev: f32, current: f32, dt_secs: f32, max_delta_per_min: f32) -> bool {
    if !prev.is_finite() || !current.is_finite() || !dt_secs.is_finite() || dt_secs < 1.0 {
        return false;
    }
    let rate_per_min = (current - prev).abs() / (dt_secs / 60.0);
    rate_per_min > max_delta_per_min
}

/// Mendeteksi sensor macet (*Persistence / Flat-line Check*) apabila nilai identik muncul
/// berturut-turut sebanyak minimal `min_consecutive` pembacaan dalam toleransi `epsilon`.
///
/// Referensi: WMO-No. 8 (*Persistence Check* untuk mendeteksi sensor *frozen/stuck*).
pub fn is_stuck_sensor(
    history: &[f32],
    current: f32,
    min_consecutive: usize,
    epsilon: f32,
) -> bool {
    if min_consecutive < 2 || history.len() + 1 < min_consecutive || !current.is_finite() {
        return false;
    }
    let tail_start = history.len() - (min_consecutive - 1);
    history[tail_start..]
        .iter()
        .all(|&v| (v - current).abs() <= epsilon)
}

/// Mengevaluasi satu parameter terhadap batas fisik, *step check*, dan *persistence check*
/// secara murni tanpa mutasi.
fn assess_parameter(
    param: Parameter,
    val: f32,
    series: &[f32],
    prev_dt_secs: Option<f32>,
    config: &OutlierConfig,
) -> Vec<AnomalyReason> {
    if !config.bounds.range_for(param).contains(val) {
        return vec![AnomalyReason::OutOfPhysicalRange(param)];
    }

    let rate_spike = series
        .last()
        .zip(prev_dt_secs)
        .filter(|&(&prev, dt)| is_rate_spike(prev, val, dt, config.rate_limits.limit_for(param)))
        .map(|_| AnomalyReason::RateSpike(param));

    let stuck = is_stuck_sensor(series, val, config.stuck_min_samples, config.stuck_epsilon)
        .then_some(AnomalyReason::StuckSensor(param));

    [rate_spike, stuck].into_iter().flatten().collect()
}

/// Menilai kualitas satu pembacaan terkalibrasi terhadap rentang fisik dan riwayatnya.
///
/// Hirarki flag kualitas mengikuti kerangka **WMO-No. 8**:
/// - `QualityFlag::Bad`: minimal satu parameter melanggar `PhysicalBounds`.
/// - `QualityFlag::Suspect`: semua parameter dalam rentang fisik, tetapi ditemukan
///   `RateSpike` atau `StuckSensor`.
/// - `QualityFlag::Good`: lolos seluruh pengujian kualitas.
pub fn assess_quality(
    current: &CalibratedValues,
    history: &[CalibratedValues],
    prev_dt_secs: Option<f32>,
    config: &OutlierConfig,
) -> (QualityFlag, Vec<AnomalyReason>) {
    let reasons: Vec<AnomalyReason> = ALL_PARAMETERS
        .iter()
        .copied()
        .flat_map(|param| {
            let series: Vec<f32> = history.iter().map(|c| c.value(param)).collect();
            assess_parameter(param, current.value(param), &series, prev_dt_secs, config)
        })
        .collect();

    let quality = if reasons
        .iter()
        .any(|r| matches!(r, AnomalyReason::OutOfPhysicalRange(_)))
    {
        QualityFlag::Bad
    } else if !reasons.is_empty() {
        QualityFlag::Suspect
    } else {
        QualityFlag::Good
    };

    (quality, reasons)
}
