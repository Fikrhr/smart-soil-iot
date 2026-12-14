//! Indeks Kualitas Tanah (Soil Quality Index - SQI) berbasis komputasi fungsional murni.
//!
//! Menghitung skor komposit 0–100 dari tiga parameter utama tanah (kelembapan, pH, dan EC)
//! beserta klasifikasi mutunya (`Excellent`, `Good`, `Moderate`, `Critical`).
//! Seluruh fungsi bersifat deterministik, tanpa mutasi input, dan tanpa efek samping.

use crate::error::{Result, SoilError};

/// Klasifikasi mutu kualitas tanah berdasarkan skor komposit SQI (0–100).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SqiCategory {
    Critical,
    Moderate,
    Good,
    Excellent,
}

/// Rincian sub-skor masing-masing parameter pembentuk SQI (0.0–100.0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SqiSubScores {
    pub moisture_score: f64,
    pub ph_score: f64,
    pub ec_score: f64,
}

/// Hasil evaluasi Indeks Kualitas Tanah komposit (0.0–100.0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoilQualityIndex {
    pub score: f64,
    pub category: SqiCategory,
    pub sub_scores: SqiSubScores,
}

/// Bobot pembentuk skor komposit SQI. Total bobot harus sama dengan `1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SqiWeights {
    pub moisture: f64,
    pub ph: f64,
    pub ec: f64,
}

impl Default for SqiWeights {
    /// Bobot komposit bawaan SQI: kelembapan `0.40`, pH `0.35`, EC `0.25` (jumlah = `1.00`).
    ///
    /// Referensi:
    /// - Wienhold, Karlen, Andrews, & Stott (2009), *Protocol for indicator scoring in the
    ///   soil management assessment framework (SMAF)* (USDA-ARS, hal. 2 & 4) & Comakli &
    ///   Turgut (2021), *Soil & Water Research* 16(4) (hal. 1 & 5): pembobotan *Minimum Data
    ///   Set* (MDS) memprioritaskan faktor pembatas utama ekosistem.
    /// - Agus & Subiksa (2008), Balittanah & ICRAF (hal. 12 & 15): pada lahan gambut, tata air
    ///   (mencegah genangan & mengering tak balik) dan kemasaman pH menjadi pembatas utama;
    ///   bobot operasional `0.40 / 0.35 / 0.25` ditetapkan tim dan dapat dikustomisasi lewat `SqiWeights`.
    fn default() -> Self {
        Self {
            moisture: 0.40,
            ph: 0.35,
            ec: 0.25,
        }
    }
}

/// Konfigurasi rentang ideal dan bobot untuk kalkulasi SQI.
///
/// Nilai bawaan disesuaikan dengan baseline lahan gambut pada `RiskConfig`
/// (`anomaly.rs`) dan dapat diganti sesuai komoditas atau jenis tanah.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SqiConfig {
    /// Batas bawah kelembapan ideal (%).
    pub moisture_ideal_min: f64,
    /// Batas atas kelembapan ideal (%).
    pub moisture_ideal_max: f64,
    /// Deviasi kelembapan (%) di luar rentang ideal yang menurunkan skor ke 0.
    pub moisture_tolerance: f64,
    /// Batas bawah pH ideal.
    pub ph_ideal_min: f64,
    /// Batas atas pH ideal.
    pub ph_ideal_max: f64,
    /// Deviasi pH di luar rentang ideal yang menurunkan skor ke 0.
    pub ph_tolerance: f64,
    /// Batas atas EC ideal (mS/cm).
    pub ec_ideal_max: f64,
    /// Kelebihan EC (mS/cm) di atas batas ideal yang menurunkan skor ke 0.
    pub ec_tolerance: f64,
    /// Bobot komposit masing-masing parameter.
    pub weights: SqiWeights,
}

impl Default for SqiConfig {
    /// Konfigurasi bawaan SQI yang diselaraskan dengan baseline lahan gambut (`RiskConfig`).
    ///
    /// Referensi:
    /// - `moisture_ideal_min: 45.0`, `moisture_ideal_max: 75.0`, `moisture_tolerance: 30.0`:
    ///   pita aman operasional lahan gambut di antara batas kering `32.2–37.4%` VWC (Kartiwa
    ///   et al., 2026, *Fire* 9(1):24, hal. 13) dan jenuh pori `84.67–86.98%` (Sajarwan et al.,
    ///   2021, *J. Tropical Soils*, hal. 1); deviasi 30% di luar pita (turun ke 15%) menurunkan
    ///   sub-skor ke `0.0` (pencegahan kering tak balik; Agus & Subiksa, 2008, hal. 12).
    /// - `ph_ideal_min: 3.5`, `ph_ideal_max: 5.5`, `ph_tolerance: 2.0`: baseline pH budidaya
    ///   lahan gambut tropis (pH alami `3–5`, cukup dinaikkan hingga `5`; Agus & Subiksa, 2008,
    ///   hal. 15 & 18); deviasi >= 2.0 unit pH (100x perubahan H⁺ pada skala logaritmik;
    ///   Khaleel & Anderson, 2025, ISU Pressbooks) menurunkan sub-skor ke `0.0`.
    /// - `ec_ideal_max: 1.0`, `ec_tolerance: 2.0`: Ayers & Westcot (1985), FAO Irrigation and
    ///   Drainage Paper No. 29 — EC <= 1.0 mS/cm optimal bagi tanaman sensitif, sedangkan
    ///   kelebihan +2.0 mS/cm (mencapai 3.0 mS/cm, batas stres berat FAO-29) menghasilkan sub-skor `0.0`.
    fn default() -> Self {
        Self {
            moisture_ideal_min: 45.0,
            moisture_ideal_max: 75.0,
            moisture_tolerance: 30.0,
            ph_ideal_min: 3.5,
            ph_ideal_max: 5.5,
            ph_tolerance: 2.0,
            ec_ideal_max: 1.0,
            ec_tolerance: 2.0,
            weights: SqiWeights::default(),
        }
    }
}

const WEIGHT_SUM_EPSILON: f64 = 1e-6;

/// Validasi rentang fisik parameter tanah (kelembapan 0–100%, pH 0–14, EC >= 0).
fn validate_inputs(moisture_pct: f64, ph: f64, ec_ms_cm: f64) -> Result<()> {
    if !moisture_pct.is_finite() || !(0.0..=100.0).contains(&moisture_pct) {
        return Err(SoilError::InvalidPhysicalRange(format!(
            "kelembapan {moisture_pct} di luar rentang 0-100%"
        )));
    }
    if !ph.is_finite() || !(0.0..=14.0).contains(&ph) {
        return Err(SoilError::InvalidPhysicalRange(format!(
            "pH {ph} di luar rentang 0-14"
        )));
    }
    if !ec_ms_cm.is_finite() || ec_ms_cm < 0.0 {
        return Err(SoilError::InvalidPhysicalRange(format!(
            "EC {ec_ms_cm} harus finite dan >= 0 mS/cm"
        )));
    }
    Ok(())
}

/// Validasi konfigurasi ambang dan bobot SQI.
fn validate_config(cfg: &SqiConfig) -> Result<()> {
    let ranges_ok = cfg.moisture_ideal_min.is_finite()
        && cfg.moisture_ideal_max.is_finite()
        && cfg.moisture_ideal_min >= 0.0
        && cfg.moisture_ideal_max <= 100.0
        && cfg.moisture_ideal_min <= cfg.moisture_ideal_max
        && cfg.ph_ideal_min.is_finite()
        && cfg.ph_ideal_max.is_finite()
        && cfg.ph_ideal_min >= 0.0
        && cfg.ph_ideal_max <= 14.0
        && cfg.ph_ideal_min <= cfg.ph_ideal_max
        && cfg.ec_ideal_max.is_finite()
        && cfg.ec_ideal_max >= 0.0;

    if !ranges_ok {
        return Err(SoilError::ComputationError(
            "rentang ideal SQI tidak valid".into(),
        ));
    }

    let tolerances_ok = cfg.moisture_tolerance.is_finite()
        && cfg.moisture_tolerance > 0.0
        && cfg.ph_tolerance.is_finite()
        && cfg.ph_tolerance > 0.0
        && cfg.ec_tolerance.is_finite()
        && cfg.ec_tolerance > 0.0;

    if !tolerances_ok {
        return Err(SoilError::ComputationError(
            "toleransi deviasi SQI harus finite dan > 0".into(),
        ));
    }

    let weights = [cfg.weights.moisture, cfg.weights.ph, cfg.weights.ec];
    if weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
        return Err(SoilError::ComputationError(
            "bobot SQI harus finite dan non-negatif".into(),
        ));
    }

    let total_weight = weights.iter().fold(0.0, |acc, w| acc + w);
    if (total_weight - 1.0).abs() > WEIGHT_SUM_EPSILON {
        return Err(SoilError::ComputationError(format!(
            "total bobot SQI harus 1.0, ditemukan {total_weight:.4}"
        )));
    }

    Ok(())
}

/// Menghitung sub-skor kelembapan tanah (0.0–100.0) berdasarkan deviasi dari rentang ideal.
///
/// Referensi fungsi skor tipe *"optimum range"* (SMAF; Wienhold, Karlen, Andrews, & Stott,
/// 2009, USDA-ARS; kurva skor linear 0–100 pada Comakli & Turgut, 2021, *Soil & Water Research*):
/// - Nilai di dalam `[moisture_ideal_min, moisture_ideal_max]` mendapat skor penuh `100.0`.
/// - Nilai di luar rentang berkurang secara linear: `((1 - deviation / tolerance) * 100)`
///   dan dibatasi ke `[0.0, 100.0]`.
pub fn calculate_moisture_subscore(moisture_pct: f64, cfg: &SqiConfig) -> f64 {
    let deviation = (cfg.moisture_ideal_min - moisture_pct)
        .max(moisture_pct - cfg.moisture_ideal_max)
        .max(0.0);
    ((1.0 - deviation / cfg.moisture_tolerance) * 100.0).clamp(0.0, 100.0)
}

/// Menghitung sub-skor pH tanah (0.0–100.0) berdasarkan deviasi dari rentang ideal.
///
/// Menggunakan kurva penilaian linear *"optimum range"* (Wienhold et al., 2009, SMAF;
/// Comakli & Turgut, 2021): pH di dalam `[ph_ideal_min, ph_ideal_max]` bernilai `100.0`,
/// dan menurun linear hingga `0.0` ketika deviasi mencapai `ph_tolerance`.
pub fn calculate_ph_subscore(ph: f64, cfg: &SqiConfig) -> f64 {
    let deviation = (cfg.ph_ideal_min - ph).max(ph - cfg.ph_ideal_max).max(0.0);
    ((1.0 - deviation / cfg.ph_tolerance) * 100.0).clamp(0.0, 100.0)
}

/// Menghitung sub-skor salinitas/EC tanah (0.0–100.0) berdasarkan kelebihan di atas batas ideal.
///
/// Menggunakan kurva penilaian *"less is better"* di atas ambang aman (Wienhold et al., 2009,
/// SMAF; Ayers & Westcot, 1985, FAO-29): EC `<= ec_ideal_max` bernilai `100.0`, lalu turun
/// linear hingga `0.0` saat kelebihan salinitas mencapai `ec_tolerance`.
pub fn calculate_ec_subscore(ec_ms_cm: f64, cfg: &SqiConfig) -> f64 {
    let excess = (ec_ms_cm - cfg.ec_ideal_max).max(0.0);
    ((1.0 - excess / cfg.ec_tolerance) * 100.0).clamp(0.0, 100.0)
}

/// Mengklasifikasikan skor SQI (0–100) ke dalam kategori mutu tanah.
///
/// Referensi:
/// - Mengacu pada klasifikasi standar indeks kualitas tanah 0–1 (diskalakan ke 0–100) pada
///   Negrete-Rodríguez et al. (2024), *Agronomy* 14(12):2793, hal. 5, Tabel 2 (`Very High:
///   0.80–1.00`, `High: 0.60–0.79`, `Moderate: 0.40–0.59`, `Low/Very Low: < 0.40`):
///   - `80.0..=100.0` => [`SqiCategory::Excellent`] (sangat baik / optimal)
///   - `60.0..80.0`   => [`SqiCategory::Good`] (baik, minor deviasi)
///   - `40.0..60.0`   => [`SqiCategory::Moderate`] (sedang, perlu koreksi)
///   - `< 40.0`       => [`SqiCategory::Critical`] (kritis, perlu intervensi segera)
pub fn classify_sqi(score: f64) -> SqiCategory {
    match score {
        s if s >= 80.0 => SqiCategory::Excellent,
        s if s >= 60.0 => SqiCategory::Good,
        s if s >= 40.0 => SqiCategory::Moderate,
        _ => SqiCategory::Critical,
    }
}

/// Menghitung Indeks Kualitas Tanah (SQI 0–100) komposit menggunakan konfigurasi kustom.
///
/// Referensi rumus agregasi berbobot (*Weighted Additive SQI*; Wienhold, Karlen, Andrews, &
/// Stott, 2009, hal. 2; Comakli & Turgut, 2021, *Soil & Water Research* 16(4), hal. 1 & 5):
/// `SQI = Σ(W_i × S_i)` dengan `Σ W_i = 1.0` dan setiap sub-skor `S_i ∈ [0, 100]`.
pub fn calculate_sqi_with(
    moisture_pct: f64,
    ph: f64,
    ec_ms_cm: f64,
    cfg: &SqiConfig,
) -> Result<SoilQualityIndex> {
    validate_inputs(moisture_pct, ph, ec_ms_cm)?;
    validate_config(cfg)?;

    let sub_scores = SqiSubScores {
        moisture_score: calculate_moisture_subscore(moisture_pct, cfg),
        ph_score: calculate_ph_subscore(ph, cfg),
        ec_score: calculate_ec_subscore(ec_ms_cm, cfg),
    };

    let weighted_components = [
        (cfg.weights.moisture, sub_scores.moisture_score),
        (cfg.weights.ph, sub_scores.ph_score),
        (cfg.weights.ec, sub_scores.ec_score),
    ];

    let score = weighted_components
        .iter()
        .fold(0.0, |acc, (weight, sub)| acc + weight * sub)
        .clamp(0.0, 100.0);

    Ok(SoilQualityIndex {
        score,
        category: classify_sqi(score),
        sub_scores,
    })
}

/// Menghitung Indeks Kualitas Tanah (SQI 0–100) komposit dari kelembapan, pH, dan EC
/// menggunakan konfigurasi bawaan lahan gambut.
pub fn calculate_sqi(moisture_pct: f64, ph: f64, ec_ms_cm: f64) -> Result<SoilQualityIndex> {
    calculate_sqi_with(moisture_pct, ph, ec_ms_cm, &SqiConfig::default())
}

#[cfg(test)]
#[path = "sqi_tests.rs"]
mod tests;
