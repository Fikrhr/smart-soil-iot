//! Kalkulasi statistik, SQI, tren, prakiraan, dan anomali tanah.

pub mod anomaly;
pub mod forecast;
pub mod sqi;
pub mod statistics;
pub mod trends;

use soil_contracts::{Confidence, QualityFlag, ReadingWindow};

/// Menghitung tingkat kepercayaan (`0.0..=1.0`) berdasarkan jumlah dan kualitas sampel.
///
/// - `QualityFlag::Good` berbobot `1.0` (sama dengan `n / 30.0` bila semua sampel baik).
/// - `QualityFlag::Suspect` berbobot `0.5` agar ketidakpastian sensor tercermin pada `Confidence`.
/// - Pembacaan non-usable (`Bad` / `Calibrating`) atau non-finite diabaikan.
pub(crate) fn quality_weighted_confidence(window: &ReadingWindow) -> Confidence {
    let effective_samples: f32 = window
        .readings
        .iter()
        .filter(|r| r.is_usable() && r.moisture_pct.is_finite())
        .map(|r| match r.quality {
            QualityFlag::Good => 1.0,
            QualityFlag::Suspect => 0.5,
            _ => 0.0,
        })
        .sum();
    Confidence::new(effective_samples / 30.0)
}
