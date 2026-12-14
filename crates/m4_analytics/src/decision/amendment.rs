//! Anggota 3: Rekomendasi pembenah tanah (ameliorasi) berdasarkan deviasi pH.
//!
//! * pH di bawah batas minimum  -> kapur dolomit (CaCO₃/Mg), menaikkan pH.
//! * pH di atas batas maksimum  -> belerang elemental (S), menurunkan pH.
//!
//! Dosis = faktor penyangga × selisih pH ke titik tengah rentang optimal.
//!
//! CATATAN AGRONOMI: faktor dolomit (pasir 150, lempung 250, liat 350 g/m² per kenaikan 1.0 pH)
//! dan belerang elemental (30, 50, 70 g/m² per penurunan 1.0 pH) mengikuti pola kapasitas sangga
//! tekstur tanah mineral (Khaleel & Anderson, 2025, Iowa State University Pressbooks; Mickelbart
//! et al., Purdue Extension HO-241-W). Tanah gambut memiliki kapasitas sangga organik yang berbeda
//! dari tanah mineral; gunakan `AmendmentConfig::peatland()` untuk rentang pH gambut (`3.5–5.5`,
//! Agus & Subiksa, 2008) dan sesuaikan faktor penyangganya bila tersedia data kalibrasi spesifik
//! tingkat kematangan gambut (fibrik/hemik/saprik).

use crate::error::{Result, SoilError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoilTexture {
    Sandy,
    Loamy,
    Clayey,
}

impl SoilTexture {
    /// Takaran kapur dolomit (`g/m²`) untuk menaikkan pH sebesar `1.0` unit (100 g/m² = 1 t/ha).
    ///
    /// Referensi agronomi:
    /// - Khaleel & Anderson (2025), *Soil pH & Base Saturation* (Iowa State University Pressbooks)
    ///   & USDA-NRCS *Soil Quality Test Kit Guide*: kapasitas sangga (*pH buffering capacity*)
    ///   meningkat seiring kandungan fraksi liat dan KTK, sehingga tanah berpasir membutuhkan
    ///   dosis kapur paling rendah (`150 g/m²` ≈ 1.5 t/ha), lempung sedang (`250 g/m²` ≈ 2.5 t/ha),
    ///   dan liat paling tinggi (`350 g/m²` ≈ 3.5 t/ha) per kenaikan 1.0 unit pH (selaras dengan
    ///   dokumen spesifikasi M4).
    pub fn lime_g_m2_per_ph(self) -> f32 {
        match self {
            SoilTexture::Sandy => 150.0,
            SoilTexture::Loamy => 250.0,
            SoilTexture::Clayey => 350.0,
        }
    }

    /// Takaran belerang elemental (`g/m²`) untuk menurunkan pH sebesar `1.0` unit.
    ///
    /// Referensi agronomi:
    /// - Mickelbart, Stanton, Hawkins, & Camberato (Purdue Extension *HO-241-W: Lowering Soil pH
    ///   for Horticulture Crops*) & Khaleel & Anderson (2025), Iowa State University Pressbooks:
    ///   oksidasi biologis belerang elemental (`S -> H₂SO₄`) memerlukan massa jauh lebih kecil
    ///   dibanding pengapuran, lebih rendah pada tanah berpasir dan meningkat pada tanah lempung
    ///   hingga liat sesuai kapasitas sangga: pasir `30 g/m²` (0.3 t/ha), lempung `50 g/m²`
    ///   (0.5 t/ha), liat `70 g/m²` (0.7 t/ha). Nilai ini merupakan taksiran awal tanah mineral
    ///   dan dapat dikustomisasi lewat `AmendmentConfig`.
    pub fn sulfur_g_m2_per_ph(self) -> f32 {
        match self {
            SoilTexture::Sandy => 30.0,
            SoilTexture::Loamy => 50.0,
            SoilTexture::Clayey => 70.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AmendmentConfig {
    pub min_ph: f32,
    pub max_ph: f32,
    pub lime_g_m2_per_ph: f32,
    pub sulfur_g_m2_per_ph: f32,
}

impl AmendmentConfig {
    pub fn for_texture(texture: SoilTexture, min_ph: f32, max_ph: f32) -> Self {
        Self {
            min_ph,
            max_ph,
            lime_g_m2_per_ph: texture.lime_g_m2_per_ph(),
            sulfur_g_m2_per_ph: texture.sulfur_g_m2_per_ph(),
        }
    }

    /// Profil bawaan lahan gambut (`pH 3.5–5.5`, target tengah `4.5`),
    /// selaras dengan `RiskConfig` dan `SqiConfig` (Agus & Subiksa, 2008).
    ///
    /// Memakai faktor penyangga `SoilTexture::Loamy` (`250 g/m²` kapur, `50 g/m²` belerang)
    /// sebagai taksiran awal yang dapat dikalibrasi ulang lewat field `AmendmentConfig`
    /// sesuai tingkat kematangan gambut lokal.
    pub fn peatland() -> Self {
        Self::for_texture(SoilTexture::Loamy, 3.5, 5.5)
    }

    /// Titik pH sasaran = tengah rentang optimal.
    pub fn target_ph(&self) -> f32 {
        (self.min_ph + self.max_ph) / 2.0
    }
}

impl Default for AmendmentConfig {
    /// Nilai bawaan spesifikasi M4: tanah mineral tekstur lempung dengan pH optimal `6.0–6.8`
    /// (target tengah `6.4`).
    ///
    /// Referensi:
    /// - Khaleel & Anderson (2025), *Soil pH & Base Saturation* (Iowa State University Pressbooks)
    ///   & Purdue Extension *HO-241-W*: rentang pH `6.0–6.8` adalah zona ketersediaan maksimum
    ///   sebagian besar unsur hara makro dan mikro pada tanah mineral.
    /// - Catatan perbedaan dengan `RiskConfig` / `SqiConfig`: kedua modul tersebut memakai default
    ///   lahan gambut (`pH 3.5–5.5`). Untuk rekomendasi ameliorasi lahan gambut, gunakan
    ///   `AmendmentConfig::peatland()` atau `AmendmentConfig::for_texture(...)`.
    fn default() -> Self {
        Self::for_texture(SoilTexture::Loamy, 6.0, 6.8)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AmendmentAction {
    ApplyAgriculturalLime {
        grams_per_m2: f32,
        target_ph: f32,
        rationale: String,
    },
    ApplyElementalSulfur {
        grams_per_m2: f32,
        target_ph: f32,
        rationale: String,
    },
}

impl AmendmentAction {
    pub fn grams_per_m2(&self) -> f32 {
        match self {
            Self::ApplyAgriculturalLime { grams_per_m2, .. }
            | Self::ApplyElementalSulfur { grams_per_m2, .. } => *grams_per_m2,
        }
    }

    pub fn target_ph(&self) -> f32 {
        match self {
            Self::ApplyAgriculturalLime { target_ph, .. }
            | Self::ApplyElementalSulfur { target_ph, .. } => *target_ph,
        }
    }

    pub fn rationale(&self) -> &str {
        match self {
            Self::ApplyAgriculturalLime { rationale, .. }
            | Self::ApplyElementalSulfur { rationale, .. } => rationale,
        }
    }
}

/// Memvalidasi nilai pH terukur serta konfigurasi rentang optimal dan faktor penyangga.
///
/// Urutan pemeriksaan:
/// 1. `current_ph` harus finite dan berada pada skala fisik pH `0..=14`.
/// 2. `min_ph` dan `max_ph` harus finite dalam `0..=14` dengan `min_ph < max_ph`.
/// 3. Faktor penyangga kapur (`lime_g_m2_per_ph`) dan belerang (`sulfur_g_m2_per_ph`) harus `> 0`.
fn validate(current_ph: f32, cfg: &AmendmentConfig) -> Result<()> {
    if !current_ph.is_finite() || !(0.0..=14.0).contains(&current_ph) {
        return Err(SoilError::InvalidPhysicalRange(format!(
            "pH {current_ph} di luar 0-14"
        )));
    }
    let range_ok = cfg.min_ph.is_finite()
        && cfg.max_ph.is_finite()
        && cfg.min_ph >= 0.0
        && cfg.max_ph <= 14.0
        && cfg.min_ph < cfg.max_ph;
    if !range_ok {
        return Err(SoilError::ComputationError(
            "rentang pH optimal tidak valid (harus 0 <= min < max <= 14)".into(),
        ));
    }
    if cfg.lime_g_m2_per_ph <= 0.0 || cfg.sulfur_g_m2_per_ph <= 0.0 {
        return Err(SoilError::ComputationError(
            "faktor penyangga harus > 0".into(),
        ));
    }
    Ok(())
}

/// Rekomendasi pembenah tanah (ameliorasi pH dalam `g/m²`) dari pH terukur.
///
/// Alur keputusan:
/// 1. Validasi input dan konfigurasi lewat `validate(current_ph, cfg)?`.
/// 2. Hitung titik sasaran `target = (min_ph + max_ph) / 2.0`.
/// 3. Jika `current_ph < min_ph` (terlalu masam) -> hitung dosis kapur dolomit
///    `(target - current_ph) * lime_g_m2_per_ph`.
/// 4. Jika `current_ph > max_ph` (terlalu basa) -> hitung dosis belerang elemental
///    `(current_ph - target) * sulfur_g_m2_per_ph`.
/// 5. Jika pH sudah berada di dalam `[min_ph, max_ph]` -> kembalikan `Ok(None)` (tidak perlu bahan).
///
/// * `Ok(None)` jika pH berada di dalam rentang optimal.
pub fn recommend_soil_amendment(
    current_ph: f32,
    cfg: &AmendmentConfig,
) -> Result<Option<AmendmentAction>> {
    validate(current_ph, cfg)?;
    let target = cfg.target_ph();

    if current_ph < cfg.min_ph {
        let grams = (target - current_ph) * cfg.lime_g_m2_per_ph;
        return Ok(Some(AmendmentAction::ApplyAgriculturalLime {
            grams_per_m2: grams,
            target_ph: target,
            rationale: format!(
                "pH tanah ({:.1}) terlalu masam (batas minimum {:.1}). Berikan kapur dolomit sebesar {:.1} g/m².",
                current_ph, cfg.min_ph, grams
            ),
        }));
    }

    if current_ph > cfg.max_ph {
        let grams = (current_ph - target) * cfg.sulfur_g_m2_per_ph;
        return Ok(Some(AmendmentAction::ApplyElementalSulfur {
            grams_per_m2: grams,
            target_ph: target,
            rationale: format!(
                "pH tanah ({:.1}) terlalu basa (batas maksimum {:.1}). Berikan belerang elemental sebesar {:.1} g/m².",
                current_ph, cfg.max_ph, grams
            ),
        }));
    }

    Ok(None)
}

#[cfg(test)]
#[path = "amendment_tests.rs"]
mod tests;
