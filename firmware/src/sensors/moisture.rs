//! Sensor kelembapan tanah kapasitif **DFRobot Gravity SEN0308** pada pin `GPIO34` (`ADC1`).

use esp_hal::Blocking;
use esp_hal::analog::adc::{Adc, AdcPin};
use esp_hal::peripherals::{ADC1, GPIO34};

use crate::config::{ADC_AVG_SAMPLES, MOISTURE_DRY_RAW, MOISTURE_WET_RAW};
use crate::sensors::sample_adc_median;

/// Hasil pembacaan kelembapan tanah dari sensor kapasitif `SEN0308`.
#[derive(Clone, Copy)]
pub struct MoistureReading {
    /// Nilai ADC 12-bit (`0..=4095`) hasil filter median 16 sampel.
    pub raw: u16,
    /// Persentase kelembapan tanah (`0.0..=100.0%`).
    pub pct: f32,
}

/// Konversi murni nilai mentah ADC 12-bit ke persentase kelembapan tanah (`0.0..=100.0%`).
///
/// Menggunakan pemetaan linear 2-titik terbalik khas sensor kapasitif: tegangan/nilai ADC
/// tinggi saat media kering (`dry_raw`) dan rendah saat jenuh air (`wet_raw`).
///
/// Rumus: `pct = clamp(((dry_raw - raw) / (dry_raw - wet_raw)) * 100.0, 0.0, 100.0)`.
///
/// Referensi: **DFRobot Wiki SKU SEN0308** (*Waterproof Capacitive Soil Moisture Sensor*,
/// prosedur kalibrasi 2-titik udara kering dan air jenuh).
pub fn raw_to_moisture(raw: u16, dry_raw: u16, wet_raw: u16) -> MoistureReading {
    let span = (dry_raw as f32) - (wet_raw as f32);
    let pct = if span.abs() > f32::EPSILON {
        (((dry_raw as f32) - (raw as f32)) / span * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    MoistureReading { raw, pct }
}

/// Driver perangkat keras (*Imperative Shell*) untuk sensor kelembapan tanah `SEN0308` di `GPIO34`.
pub struct MoistureSensor<'d> {
    pin: AdcPin<GPIO34<'d>, ADC1<'d>>,
}

impl<'d> MoistureSensor<'d> {
    /// Menginisialisasi driver `MoistureSensor` dengan pin `ADC1` (`GPIO34`) yang sudah aktif.
    pub fn new(pin: AdcPin<GPIO34<'d>, ADC1<'d>>) -> Self {
        Self { pin }
    }

    /// Membaca 16 sampel ADC1 secara bertahap (jeda `2 ms`), menerapkan filter median via
    /// `sample_adc_median`, lalu mengonversinya dengan fungsi murni `raw_to_moisture`.
    pub fn read(&mut self, adc: &mut Adc<'d, ADC1<'d>, Blocking>) -> MoistureReading {
        let raw = sample_adc_median::<ADC_AVG_SAMPLES, _>(
            || loop {
                if let Ok(v) = adc.read_oneshot(&mut self.pin) {
                    break v;
                }
            },
            2,
        );
        raw_to_moisture(raw, MOISTURE_DRY_RAW, MOISTURE_WET_RAW)
    }
}
