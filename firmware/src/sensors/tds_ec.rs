//! Sensor konduktivitas listrik & padatan terlarut **DFRobot Gravity Analog TDS/EC Meter V1.0
//! (SKU: SEN0244)** pada `GPIO32` (`ADC1`).
//!
//! Memisahkan **Functional Core** (`raw_to_tds_ec` dan penyangga imutabel `TdsSampleBuffer`)
//! dari **Imperative Shell** (`TdsEcSensor` yang membaca `ADC1`).

use esp_hal::Blocking;
use esp_hal::analog::adc::{Adc, AdcPin};
use esp_hal::peripherals::{ADC1, GPIO32};

use crate::config::{
    ADC_VREF, TDS_ADC_OFFSET_V, TDS_ADC_OVERSAMPLING, TDS_DEFAULT_TEMP_C, TDS_K_VALUE,
    TDS_SAMPLE_COUNT, TDS_TRIM_COUNT,
};
use crate::filter::trimmed_mean_u16;

/// Nilai maksimum cacah ADC 12-bit ESP32 (`2^12 - 1 = 4095`).
const ADC_12BIT_MAX: f32 = 4095.0;

/// Koefisien kompensasi suhu standar larutan (`2% / °C` terhadap suhu referensi `25.0 °C`).
///
/// Referensi: **DFRobot SEN0244 Wiki** dan standar pengukuran konduktivitas **ISO 7888**.
const TEMP_COMP_COEFF_PER_C: f32 = 0.02;

/// Faktor konversi satuan SI `µS/cm -> mS/cm` (`1 mS/cm = 1000 µS/cm`, BIPM SI Brochure).
const US_PER_MS: f32 = 1_000.0;

/// Faktor konversi standar `EC (µS/cm) -> TDS (ppm)` (`0.5`, DFRobot SEN0244 Wiki).
const EC_TO_TDS_FACTOR: f32 = 0.5;

/// Hasil pembacaan sensor Gravity TDS/EC V1.0 (`SEN0244`).
#[derive(Clone, Copy)]
pub struct TdsEcReading {
    /// Nilai ADC 12-bit (`0..=4095`) hasil *trimmed mean* buffer sampel.
    pub raw_12bit: u16,
    /// Tegangan keluaran probe terkompensasi *offset* ADC (Volt).
    pub voltage: f32,
    /// Konduktivitas listrik dalam satuan kontrak `mS/cm`.
    pub ec_ms_cm: f32,
    /// Estimasi *Total Dissolved Solids* dalam `ppm`.
    pub tds_ppm: f32,
    /// `true` apabila kompensasi suhu memakai pembacaan aktual DS18B20 (`0..=60 °C`).
    pub temp_compensated: bool,
}

/// Konversi murni hasil filter ADC ke EC (`mS/cm`) dan TDS (`ppm`) dengan kompensasi suhu
/// dan koreksi *deadzone offset* ADC.
///
/// Persamaan fisika dan kalibrasi:
/// 1. Tegangan: `V = raw_filtered * (vref / 4095.0) + adc_offset_v` (bila `raw_filtered > 0`).
/// 2. Kompensasi suhu (ref `25 °C`, `2% / °C`):
///    `comp_coeff = 1.0 + 0.02 * (T_eff - 25.0)`, `V_comp = V / comp_coeff`.
/// 3. Polinomial kubik kalibrasi **DFRobot Gravity TDS/EC SEN0244**:
///    `EC (µS/cm) = (133.42 * V_comp^3 - 255.86 * V_comp^2 + 857.39 * V_comp) * k_value`.
/// 4. Konversi satuan kontrak:
///    `EC (mS/cm) = EC (µS/cm) / 1000.0` dan `TDS (ppm) = EC (µS/cm) * 0.5`.
///
/// Referensi: **DFRobot Wiki SKU SEN0244** (*Gravity Analog TDS Sensor / Meter*) & **ISO 7888**.
pub fn raw_to_tds_ec(
    raw_filtered: u16,
    temp_c: Option<f32>,
    vref: f32,
    adc_offset_v: f32,
    k_value: f32,
) -> TdsEcReading {
    let voltage = if raw_filtered == 0 {
        0.0
    } else {
        let v = (raw_filtered as f32) * (vref / ADC_12BIT_MAX) + adc_offset_v;
        if v.is_finite() && v > 0.0 { v } else { 0.0 }
    };

    let (effective_temp, temp_compensated) = match temp_c {
        Some(t) if t.is_finite() && (0.0..=60.0).contains(&t) => (t, true),
        _ => (TDS_DEFAULT_TEMP_C, false),
    };

    let comp_coeff = 1.0 + TEMP_COMP_COEFF_PER_C * (effective_temp - TDS_DEFAULT_TEMP_C);
    let comp_v = voltage / comp_coeff;

    let ec_us_cm = if voltage <= 0.0 {
        0.0
    } else {
        let ec = (133.42 * comp_v * comp_v * comp_v - 255.86 * comp_v * comp_v + 857.39 * comp_v)
            * k_value;
        if ec.is_finite() && ec > 0.0 { ec } else { 0.0 }
    };

    TdsEcReading {
        raw_12bit: raw_filtered,
        voltage,
        ec_ms_cm: ec_us_cm / US_PER_MS,
        tds_ppm: ec_us_cm * EC_TO_TDS_FACTOR,
        temp_compensated,
    }
}

/// *Ring buffer* imutabel (*Functional Core*) untuk menampung hingga `TDS_SAMPLE_COUNT` (`30`)
/// sampel ADC TDS/EC sebelum disaring dengan *trimmed mean*.
#[derive(Clone, Copy)]
pub struct TdsSampleBuffer {
    samples: [u16; TDS_SAMPLE_COUNT],
    write_idx: usize,
    count: usize,
}

impl TdsSampleBuffer {
    /// Membuat `TdsSampleBuffer` kosong baru.
    pub const fn new() -> Self {
        Self {
            samples: [0; TDS_SAMPLE_COUNT],
            write_idx: 0,
            count: 0,
        }
    }

    /// Mengembalikan `true` jika buffer belum berisi satu sampel pun.
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Mengembalikan salinan `TdsSampleBuffer` baru dengan satu sampel ditambahkan pada
    /// posisi *ring buffer* berikutnya secara imutabel (tanpa mutasi in-place).
    pub fn push(self, sample: u16) -> Self {
        let target_idx = self.write_idx;
        let next_samples = core::array::from_fn(|i| {
            if i == target_idx {
                sample
            } else {
                self.samples[i]
            }
        });
        Self {
            samples: next_samples,
            write_idx: (target_idx + 1) % TDS_SAMPLE_COUNT,
            count: self.count.saturating_add(1).min(TDS_SAMPLE_COUNT),
        }
    }

    /// Menghitung nilai ADC terfilter memakai *trimmed mean* (`TDS_TRIM_COUNT = 6` di tiap ujung).
    pub fn filtered_raw(&self) -> u16 {
        trimmed_mean_u16::<TDS_SAMPLE_COUNT>(&self.samples[..self.count], TDS_TRIM_COUNT)
            .unwrap_or(0)
    }
}

impl Default for TdsSampleBuffer {
    /// Mengembalikan `TdsSampleBuffer::new()`.
    fn default() -> Self {
        Self::new()
    }
}

/// Driver perangkat keras (*Imperative Shell*) untuk sensor Gravity TDS/EC `SEN0244` di `GPIO32`.
pub struct TdsEcSensor<'d> {
    pin: AdcPin<GPIO32<'d>, ADC1<'d>>,
    buffer: TdsSampleBuffer,
}

impl<'d> TdsEcSensor<'d> {
    /// Menginisialisasi driver `TdsEcSensor` dengan pin `ADC1` (`GPIO32`) dan buffer kosong.
    pub fn new(pin: AdcPin<GPIO32<'d>, ADC1<'d>>) -> Self {
        Self {
            pin,
            buffer: TdsSampleBuffer::new(),
        }
    }

    /// Mereset *ring buffer* sampel dengan menggantinya ke `TdsSampleBuffer::new()`.
    pub fn reset_samples(&mut self) {
        self.buffer = TdsSampleBuffer::new();
    }

    /// Mengambil 1 titik sampel dengan *oversampling* 16x (dipanggil tiap `100 ms` selama
    /// fase pengukuran) lalu menyimpannya melalui transisi imutabel `TdsSampleBuffer::push`.
    pub fn sample_once(&mut self, adc: &mut Adc<'d, ADC1<'d>, Blocking>) {
        let sum: u32 = (0..TDS_ADC_OVERSAMPLING).fold(0u32, |acc, _| {
            let val = loop {
                if let Ok(v) = adc.read_oneshot(&mut self.pin) {
                    break v;
                }
            };
            acc + val as u32
        });

        let oversampled = (sum / TDS_ADC_OVERSAMPLING as u32) as u16;
        self.buffer = self.buffer.push(oversampled);
    }

    /// Menghitung pembacaan akhir TDS/EC dari sampel yang terkumpul menggunakan *trimmed mean*
    /// dan fungsi murni `raw_to_tds_ec` (dengan kompensasi suhu dari DS18B20 bila tersedia).
    pub fn compute(
        &mut self,
        adc: &mut Adc<'d, ADC1<'d>, Blocking>,
        temp_c: Option<f32>,
    ) -> TdsEcReading {
        if self.buffer.is_empty() {
            self.sample_once(adc);
        }

        let raw_filtered = self.buffer.filtered_raw();
        raw_to_tds_ec(
            raw_filtered,
            temp_c,
            ADC_VREF,
            TDS_ADC_OFFSET_V,
            TDS_K_VALUE,
        )
    }
}
