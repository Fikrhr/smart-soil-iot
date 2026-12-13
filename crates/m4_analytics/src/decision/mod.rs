//! Mesin keputusan preskriptif (Anggota 3): irigasi dan ameliorasi.

pub mod amendment;
pub mod irrigation;

use soil_contracts::{Confidence, Parameter, Provenance, ReadingWindow};

use crate::analytics::{quality_weighted_confidence, statistics};
use crate::error::{Result, SoilError};
use crate::{ID, VERSION};

pub use amendment::{recommend_soil_amendment, AmendmentAction, AmendmentConfig, SoilTexture};
pub use irrigation::{
    calculate_irrigation, calculate_water_deficit, IrrigationConfig, IrrigationRecommendation,
};

/// Konfigurasi gabungan DSS untuk satu petak.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DecisionConfig {
    pub irrigation: IrrigationConfig,
    pub amendment: AmendmentConfig,
}

/// Hasil DSS untuk satu jendela data: nilai yang dipakai, tindakan yang disarankan,
/// tingkat keyakinan (*confidence*), serta jejak asal-usul keputusan (*provenance*).
#[derive(Debug, Clone, PartialEq)]
pub struct Prescription {
    pub sample_count: usize,
    /// Kelembapan pembacaan usable TERAKHIR (dasar keputusan irigasi).
    pub current_moisture_pct: f32,
    /// Rata-rata pH jendela (pH berubah lambat, rata-rata meredam noise).
    pub mean_ph: f32,
    pub irrigation: Option<IrrigationRecommendation>,
    pub amendment: Option<AmendmentAction>,
    /// Tingkat kepercayaan rekomendasi berbobot kualitas sampel (`Good = 1.0`, `Suspect = 0.5`).
    pub confidence: Confidence,
    /// Jejak asal-usul keputusan DSS (sumber, versi, metode, dan ringkasan parameter masukan).
    pub provenance: Provenance,
}

/// Susun resep tindakan dari jendela pembacaan (hanya pembacaan `usable`, sama seperti pipeline M4).
///
/// * Irigasi memakai kelembapan pembacaan terakhir: menyiram adalah keputusan "sekarang",
///   rata-rata jendela akan menyembunyikan tanah yang sedang cepat mengering.
/// * Ameliorasi memakai rata-rata pH jendela.
/// * Menyertakan `confidence` dan `provenance` secara deterministik (`generated_at = window.to`)
///   agar setiap rekomendasi dapat diaudit dan siap disinkronkan dengan Modul 5.
pub fn prescribe(window: &ReadingWindow, cfg: &DecisionConfig) -> Result<Prescription> {
    let moisture_series = window.series(Parameter::Moisture);
    let current_moisture = moisture_series
        .iter()
        .max_by_key(|(ts, _)| *ts)
        .map(|(_, v)| *v)
        .ok_or(SoilError::EmptyDataset)?;

    let ph: Vec<f64> = window
        .series(Parameter::Ph)
        .iter()
        .map(|(_, v)| f64::from(*v))
        .collect();
    let mean_ph = statistics::mean(&ph).ok_or(SoilError::EmptyDataset)? as f32;

    let sample_count = moisture_series.len();
    let confidence = quality_weighted_confidence(window);
    let provenance = Provenance {
        source: ID.into(),
        version: VERSION.into(),
        method: "functional_dss_m4".into(),
        inputs: vec![
            format!("samples={sample_count}"),
            format!("current_moisture_pct={current_moisture:.2}"),
            format!("mean_ph={mean_ph:.2}"),
            format!(
                "target_moisture_pct={:.1}",
                cfg.irrigation.target_moisture_pct
            ),
            format!(
                "optimal_ph_range={:.1}..={:.1}",
                cfg.amendment.min_ph, cfg.amendment.max_ph
            ),
        ],
        generated_at: window.to,
    };

    Ok(Prescription {
        sample_count,
        current_moisture_pct: current_moisture,
        mean_ph,
        irrigation: calculate_irrigation(current_moisture, &cfg.irrigation)?,
        amendment: recommend_soil_amendment(mean_ph, &cfg.amendment)?,
        confidence,
        provenance,
    })
}

#[cfg(test)]
#[path = "decision_tests.rs"]
mod tests;
