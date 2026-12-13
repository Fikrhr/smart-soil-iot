//! Kumpulan driver lima sensor tanah beserta fungsi transformasi murninya.
//!
//! Setiap submodul memisahkan **Functional Core** (fungsi konversi, validasi CRC, parser
//! frame, dan penyaringan buffer imutabel) dari **Imperative Shell** (akses register `esp-hal`).

pub mod moisture;
pub mod npk;
pub mod ph_dms;
pub mod tds_ec;
pub mod temperature;

use esp_hal::time::{Duration, Instant};

use crate::filter::median_u16;

/// Menunda eksekusi secara aktif (*busy-wait*) selama `ms` milidetik.
pub fn delay_ms(ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {}
}

/// Menunda eksekusi secara aktif (*busy-wait*) selama `us` mikrodetik untuk pewaktuan 1-Wire.
pub fn delay_us(us: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_micros(us) {}
}

/// *Higher-Order Function* bersama untuk mengambil `N` sampel ADC dengan jeda antar-sampel
/// lalu meredam *impulse noise* menggunakan `median_u16`.
///
/// Menggunakan `core::array::from_fn` sehingga submodul sensor (`moisture` dan `ph_dms`)
/// tidak perlu mengulang loop imperatif atau mendeklarasikan larik `mut`.
pub fn sample_adc_median<const N: usize, F>(mut read_once: F, delay_between_ms: u64) -> u16
where
    F: FnMut() -> u16,
{
    let samples: [u16; N] = core::array::from_fn(|_| {
        let reading = read_once();
        delay_ms(delay_between_ms);
        reading
    });
    median_u16::<N>(&samples).unwrap_or(0)
}
