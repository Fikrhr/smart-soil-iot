//! Sensor pH tanah analog + **Modul DMS** pada `GPIO35` (`ADC1`), kontrol aktif-LOW `GPIO13`,
//! dan indikator LED built-in `GPIO2`.

use esp_hal::Blocking;
use esp_hal::analog::adc::{Adc, AdcPin};
use esp_hal::gpio::Output;
use esp_hal::peripherals::{ADC1, GPIO35};

use crate::config::{ADC_AVG_SAMPLES, PH_INTERCEPT, PH_SLOPE};
use crate::sensors::sample_adc_median;

/// Hasil pembacaan sensor pH tanah beserta representasi ADC 12-bit dan 10-bit.
#[derive(Clone, Copy)]
pub struct PhReading {
    /// Nilai ADC 12-bit (`0..=4095`) hasil filter median 16 sampel.
    pub raw_12bit: u16,
    /// Nilai ADC terkonversi ke skala 10-bit (`0..=1023`, melalui `raw_12bit >> 2`).
    pub adc_10bit: u16,
    /// Nilai pH terkalibrasi pada rentang valid `0.0..=14.0`, atau `None` jika di luar batas.
    pub value: Option<f32>,
}

/// Konversi murni nilai ADC 12-bit ESP32 ke skala pH terkalibrasi (`0.0..=14.0`).
///
/// Langkah konversi:
/// 1. `adc_10bit = raw_12bit >> 2`: menyelaraskan resolusi ADC 12-bit ESP32 (`0..=4095`)
///    ke skala 10-bit (`0..=1023`, setara ADC standar 10-bit) karena koefisien regresi modul
///    DMS diturunkan pada domain 10-bit (`4096 / 4 = 1024`).
/// 2. `pH = slope * adc_10bit + intercept`: persamaan regresi linear 2-titik dari larutan
///    buffer standar pH 4.0 dan pH 7.0.
/// 3. Validasi rentang skala pH Sorensen `0.0..=14.0`.
pub fn raw_to_ph(raw_12bit: u16, slope: f32, intercept: f32) -> PhReading {
    let adc_10bit = raw_12bit >> 2;
    let raw_ph = slope * (adc_10bit as f32) + intercept;
    let value = if raw_ph.is_finite() && (0.0..=14.0).contains(&raw_ph) {
        Some(raw_ph)
    } else {
        None
    };

    PhReading {
        raw_12bit,
        adc_10bit,
        value,
    }
}

/// Driver perangkat keras (*Imperative Shell*) untuk probe pH tanah + modul DMS.
pub struct PhDmsSensor<'d> {
    pin: AdcPin<GPIO35<'d>, ADC1<'d>>,
    dms: Output<'d>,
    led: Output<'d>,
}

impl<'d> PhDmsSensor<'d> {
    /// Menginisialisasi driver `PhDmsSensor` dalam keadaan non-aktif (`DMS = HIGH`, `LED = LOW`).
    pub fn new(
        pin: AdcPin<GPIO35<'d>, ADC1<'d>>,
        mut dms: Output<'d>,
        mut led: Output<'d>,
    ) -> Self {
        dms.set_high(); // Non-aktif (active-LOW)
        led.set_low();
        Self { pin, dms, led }
    }

    /// Mengaktifkan modul DMS (`LOW`) dan menyalakan LED indikator `GPIO2` untuk memulai
    /// fase stabilisasi pengukuran pH selama 10 detik.
    pub fn start_measurement(&mut self) {
        self.dms.set_low();
        self.led.set_high();
    }

    /// Membaca 16 sampel ADC1 (`GPIO35`) dengan filter median, segera mematikan modul DMS
    /// (`HIGH`) dan LED `GPIO2` untuk memasuki fase *cooldown* 3 detik, lalu mengonversi
    /// nilai mentah ke pH melalui fungsi murni `raw_to_ph`.
    pub fn read_and_stop(&mut self, adc: &mut Adc<'d, ADC1<'d>, Blocking>) -> PhReading {
        let raw_12bit = sample_adc_median::<ADC_AVG_SAMPLES, _>(
            || loop {
                if let Ok(v) = adc.read_oneshot(&mut self.pin) {
                    break v;
                }
            },
            2,
        );

        self.dms.set_high();
        self.led.set_low();

        raw_to_ph(raw_12bit, PH_SLOPE, PH_INTERCEPT)
    }
}
