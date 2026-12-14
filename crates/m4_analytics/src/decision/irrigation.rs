//! Anggota 3: Sistem Pendukung Keputusan (DSS) Irigasi.
//!
//! Defisit air dihitung dari selisih kelembapan terhadap target (kapasitas lapang)
//! dikali kedalaman zona perakaran:
//!
//! ```text
//! defisit (L/m²) = (target% − aktual%) / 100 × kedalaman_perakaran (mm)
//! ```
//!
//! (1 mm air di atas 1 m² = 1 liter, sehingga hasilnya langsung dalam L/m².)

use crate::error::{Result, SoilError};

/// Parameter irigasi. Semua nilai bisa diganti per petak/komoditas (bukan angka tertanam).
#[derive(Debug, Clone, PartialEq)]
pub struct IrrigationConfig {
    /// Kelembapan tujuan (kapasitas lapang), % VWC.
    pub target_moisture_pct: f32,
    /// Kedalaman zona perakaran, cm.
    pub root_depth_cm: f32,
    /// Debit emitter per luas petak, L/jam per m².
    pub emitter_flow_lph_per_m2: f32,
}

impl Default for IrrigationConfig {
    /// Nilai bawaan dari dokumen spesifikasi M4 (target 70%, akar 25 cm, emitter 25 L/jam/m²).
    ///
    /// Referensi agronomi:
    /// - `target_moisture_pct: 70.0`: target kelembapan operasional lahan gambut (berada di
    ///   dalam pita aman `45–75%` VWC dengan margin aerasi ~15% di bawah titik jenuh pori
    ///   `84.67–86.98%` pada Sajarwan et al., 2021, *J. Tropical Soils*, hal. 1).
    /// - `root_depth_cm: 25.0`: nilai awal zona perakaran dangkal dari spesifikasi M4, selaras
    ///   dengan rentang perakaran tanaman hortikultura dangkal pada Allen et al. (1998), FAO-56
    ///   Tabel 22 (mis. stroberi `0.2–0.3 m` / `20–30 cm`, sayuran kecil `0.3–0.5 m`).
    /// - `emitter_flow_lph_per_m2: 25.0`: laju aplikasi irigasi mikro/sprinkler-drip petak
    ///   (`25 L/jam/m² = 25 mm/jam`; Phocaides, 2007, FAO & spesifikasi aktuator M4, dapat diubah
    ///   per konfigurasi petak).
    fn default() -> Self {
        Self {
            target_moisture_pct: 70.0,
            root_depth_cm: 25.0,
            emitter_flow_lph_per_m2: 25.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrrigationRecommendation {
    pub water_volume_liters_per_m2: f32,
    pub recommended_duration_minutes: u32,
    pub moisture_deficit_pct: f32,
    pub reason: String,
}

/// Defisit air (L/m²) menuju kelembapan target. Bernilai 0 jika tanah sudah cukup basah.
///
/// Referensi rumus (Allen et al., 1998, *Crop Evapotranspiration*, FAO Irrigation and
/// Drainage Paper No. 56 — persamaan neraca air zona perakaran):
/// - `D (mm) = ((θ_target − θ_aktual) / 100) × Z_r (mm)`, dengan `Z_r (mm) = root_depth_cm × 10`.
/// - Karena tinggi air `1 mm` di atas luas `1 m²` tepat sama dengan volume `1 liter`
///   (`0.001 m × 1 m² = 0.001 m³ = 1 L`), nilai `D (mm)` langsung setara dengan `L/m²`.
pub fn calculate_water_deficit(
    current_moisture_pct: f32,
    target_moisture_pct: f32,
    root_depth_cm: f32,
) -> f32 {
    let deficit_pct = (target_moisture_pct - current_moisture_pct).max(0.0);
    // urutan perkalian dijaga agar hasil bulat (mis. 32 × 250 / 100 = 80) tetap presisi di f32
    deficit_pct * (root_depth_cm * 10.0) / 100.0
}

/// Validasi batas fisik sensor dan asumsi konfigurasi irigasi.
///
/// Asumsi & dasar validasi:
/// - `current_moisture_pct ∈ [0, 100]%`: batas fisik persentase kadar air volumetrik (VWC).
/// - `target_moisture_pct ∈ (0, 100]%`: target penyiraman harus `> 0%` (target 0% tidak
///   bermakna secara agronomis karena tidak mungkin menyiram menuju tanah kering mutlak)
///   dan `<= 100%` (batas jenuh fisik).
/// - `root_depth_cm > 0` dan `emitter_flow_lph_per_m2 > 0`: mencegah pembagian nol dan
///   volume negatif saat menghitung durasi irigasi.
fn validate(current_moisture_pct: f32, cfg: &IrrigationConfig) -> Result<()> {
    if !current_moisture_pct.is_finite() || !(0.0..=100.0).contains(&current_moisture_pct) {
        return Err(SoilError::InvalidPhysicalRange(format!(
            "kelembapan {current_moisture_pct} di luar 0-100%"
        )));
    }
    if !cfg.target_moisture_pct.is_finite()
        || cfg.target_moisture_pct <= 0.0
        || cfg.target_moisture_pct > 100.0
    {
        return Err(SoilError::InvalidPhysicalRange(format!(
            "target kelembapan {} di luar (0, 100]%",
            cfg.target_moisture_pct
        )));
    }
    if !cfg.root_depth_cm.is_finite() || cfg.root_depth_cm <= 0.0 {
        return Err(SoilError::ComputationError(
            "kedalaman perakaran harus > 0 cm".into(),
        ));
    }
    if !cfg.emitter_flow_lph_per_m2.is_finite() || cfg.emitter_flow_lph_per_m2 <= 0.0 {
        return Err(SoilError::ComputationError(
            "debit emitter harus > 0 L/jam/m²".into(),
        ));
    }
    Ok(())
}

/// Hitung rekomendasi irigasi (volume air dalam `L/m²` dan durasi penyiraman dalam menit).
///
/// Referensi rumus (FAO Irrigation and Drainage Paper No. 56; Phocaides, 2007, *Handbook on
/// Pressurized Irrigation Techniques*, FAO):
/// - Volume air (`L/m²`): `V = calculate_water_deficit(current, target, root_depth_cm)`.
/// - Durasi penyiraman (menit): `t = (V / Q) × 60`, dengan `Q` adalah laju aplikasi emitter
///   (`L/jam/m²`), lalu dibulatkan ke atas (`ceil`, minimal 1 menit) agar defisit air
///   terpenuhi penuh dan sesuai resolusi timer pompa/katup irigasi.
///
/// * `Ok(None)`  : kelembapan sudah mencapai target, tidak perlu menyiram.
/// * `Ok(Some)`  : volume (L/m²) dan durasi (menit, dibulatkan ke atas).
/// * `Err(_)`    : masukan di luar batas fisik atau konfigurasi tidak valid.
pub fn calculate_irrigation(
    current_moisture_pct: f32,
    cfg: &IrrigationConfig,
) -> Result<Option<IrrigationRecommendation>> {
    validate(current_moisture_pct, cfg)?;

    if current_moisture_pct >= cfg.target_moisture_pct {
        return Ok(None);
    }

    let deficit_pct = cfg.target_moisture_pct - current_moisture_pct;
    let volume = calculate_water_deficit(
        current_moisture_pct,
        cfg.target_moisture_pct,
        cfg.root_depth_cm,
    );

    // volume × 60 / debit dihitung dulu baru dibulatkan; toleransi kecil menahan
    // noise floating-point agar 192.0000x tidak menjadi 193 menit.
    let minutes = volume * 60.0 / cfg.emitter_flow_lph_per_m2;
    let duration = (minutes - 1e-3).ceil().max(1.0) as u32;

    Ok(Some(IrrigationRecommendation {
        water_volume_liters_per_m2: volume,
        recommended_duration_minutes: duration,
        moisture_deficit_pct: deficit_pct,
        reason: format!(
            "Kelembapan ({:.1}%) di bawah target ({:.1}%). Defisit {:.1}% setara {:.1} L/m² pada akar {:.0} cm.",
            current_moisture_pct, cfg.target_moisture_pct, deficit_pct, volume, cfg.root_depth_cm
        ),
    }))
}

#[cfg(test)]
#[path = "irrigation_tests.rs"]
mod tests;
