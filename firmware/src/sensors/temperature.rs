//! Sensor suhu tanah digital **DS18B20** (protokol 1-Wire) pada pin `GPIO4`.
//!
//! Referensi protokol, timing, perintah ROM/fungsi, resolusi 12-bit, dan polinomial CRC-8:
//! **Datasheet DS18B20 Programmable Resolution 1-Wire Digital Thermometer**
//! (Maxim Integrated / Analog Devices).

use esp_hal::gpio::{DriveMode, Flex, InputConfig, OutputConfig, Pull};
use esp_hal::peripherals::GPIO4;

use crate::sensors::delay_us;

/// Perintah 1-Wire `Skip ROM` (`0xCC`) untuk komunikasi tunggal pada bus tanpa pencarian alamat.
const CMD_SKIP_ROM: u8 = 0xCC;

/// Perintah 1-Wire `Convert T` (`0x44`) untuk memulai konversi suhu internal (maks `750 ms` pada 12-bit).
const CMD_CONVERT_T: u8 = 0x44;

/// Perintah 1-Wire `Read Scratchpad` (`0xBE`) untuk membaca 9 byte register hasil suhu & CRC.
const CMD_READ_SCRATCHPAD: u8 = 0xBE;

/// Polinomial refleksi CRC-8 Maxim/Dallas (`0x8C` = refleksi bit dari `x^8 + x^5 + x^4 + 1`).
const DALLAS_CRC8_POLY: u8 = 0x8C;

/// Faktor resolusi 12-bit DS18B20: `1 LSB = 0.0625 °C = 1 / 16 °C` (Datasheet DS18B20).
const DS18B20_12BIT_DIVISOR: f32 = 16.0;

/// Hasil pembacaan suhu tanah tervalidasi CRC-8 dalam derajat Celsius (`°C`).
#[derive(Clone, Copy)]
pub struct TemperatureReading {
    /// Suhu tanah dalam derajat Celsius (`-55.0..=125.0 °C`).
    pub celsius: f32,
}

/// Menghitung CRC-8 Maxim/Dallas secara murni (tanpa `mut`) menggunakan `fold` bersarang.
///
/// Menggunakan polinomial refleksi `0x8C` (`x^8 + x^5 + x^4 + 1`) sesuai spesifikasi
/// **Datasheet DS18B20** untuk memverifikasi integritas 8 byte pertama *scratchpad*.
pub fn crc8(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |crc, &byte| {
        (0..8)
            .fold((crc, byte), |(c, b), _| {
                let mix = (c ^ b) & 0x01;
                let next_c = if mix != 0 {
                    (c >> 1) ^ DALLAS_CRC8_POLY
                } else {
                    c >> 1
                };
                (next_c, b >> 1)
            })
            .0
    })
}

/// Memvalidasi dan mengonversi 9 byte *scratchpad* DS18B20 menjadi suhu Celsius secara murni.
///
/// Langkah validasi:
/// 1. Menolak frame korup serba `0x00` (kabel korslet ke GND) atau serba `0xFF` (bus terputus).
/// 2. Memverifikasi `crc8(&scratchpad[..8]) == scratchpad[8]`.
/// 3. Mengonversi bilangan bertanda 16-bit *little-endian* (`raw / 16.0`, resolusi `0.0625 °C`).
/// 4. Memastikan suhu berada pada rentang operasional DS18B20 (`-55.0..=125.0 °C`).
pub fn parse_scratchpad(scratchpad: &[u8; 9]) -> Option<TemperatureReading> {
    if *scratchpad == [0u8; 9] || *scratchpad == [0xFF; 9] {
        return None;
    }
    if crc8(&scratchpad[..8]) != scratchpad[8] {
        return None;
    }

    let raw = i16::from_le_bytes([scratchpad[0], scratchpad[1]]);
    let celsius = (raw as f32) / DS18B20_12BIT_DIVISOR;
    if celsius.is_finite() && (-55.0..=125.0).contains(&celsius) {
        Some(TemperatureReading { celsius })
    } else {
        None
    }
}

/// Driver perangkat keras (*Imperative Shell*) bit-banging 1-Wire untuk sensor `DS18B20` di `GPIO4`.
pub struct Ds18b20Sensor<'d> {
    pin: Flex<'d>,
}

impl<'d> Ds18b20Sensor<'d> {
    /// Menginisialisasi `GPIO4` dalam mode *open-drain* dengan *internal pull-up* untuk bus 1-Wire.
    pub fn new(gpio4: GPIO4<'d>) -> Self {
        let mut pin = Flex::new(gpio4);
        pin.apply_output_config(
            &OutputConfig::default()
                .with_drive_mode(DriveMode::OpenDrain)
                .with_pull(Pull::Up),
        );
        pin.apply_input_config(&InputConfig::default().with_pull(Pull::Up));
        pin.set_high();
        pin.set_output_enable(true);
        pin.set_input_enable(true);

        Self { pin }
    }

    /// Mengirim pulsa *reset* 1-Wire (`480 µs` LOW) lalu mendeteksi *presence pulse* DS18B20
    /// (`70 µs` tunggu + `410 µs` pelepasan) sesuai timing Datasheet DS18B20.
    fn reset(&mut self) -> bool {
        self.pin.set_low();
        delay_us(480);
        let present = critical_section::with(|_| {
            self.pin.set_high();
            delay_us(70);
            self.pin.is_low()
        });
        delay_us(410);
        present
    }

    /// Menulis 1 bit pada bus 1-Wire (slot `6/64 µs` untuk bit `1`, `60/10 µs` untuk bit `0`).
    ///
    /// Dibungkus `critical_section::with` agar interupsi `esp-rtos` / Wi-Fi tidak menggeser
    /// pewaktuan mikrodetik selama transaksi satu bit (~70 µs, Datasheet DS18B20).
    fn write_bit(&mut self, bit: bool) {
        critical_section::with(|_| {
            if bit {
                self.pin.set_low();
                delay_us(6);
                self.pin.set_high();
                delay_us(64);
            } else {
                self.pin.set_low();
                delay_us(60);
                self.pin.set_high();
                delay_us(10);
            }
        });
    }

    /// Membaca 1 bit dari bus 1-Wire (pulsa mulai `6 µs`, sampling di `+9 µs`, pemulihan `55 µs`).
    ///
    /// Dibungkus `critical_section::with` agar sampling di `+9 µs` tetap presisi saat Wi-Fi aktif.
    fn read_bit(&mut self) -> bool {
        critical_section::with(|_| {
            self.pin.set_low();
            delay_us(6);
            self.pin.set_high();
            delay_us(9);
            let bit = self.pin.is_high();
            delay_us(55);
            bit
        })
    }

    /// Menulis 1 byte LSB-first pada bus 1-Wire secara deklaratif menggunakan iterator.
    fn write_byte(&mut self, byte: u8) {
        (0..8).for_each(|bit_idx| self.write_bit(((byte >> bit_idx) & 0x01) != 0));
    }

    /// Membaca 1 byte LSB-first dari bus 1-Wire menggunakan `fold` tanpa variabel `mut`.
    fn read_byte(&mut self) -> u8 {
        (0..8).fold(0u8, |acc, bit_idx| {
            if self.read_bit() {
                acc | (1 << bit_idx)
            } else {
                acc
            }
        })
    }

    /// Memicu konversi suhu DS18B20 (`Skip ROM` + `Convert T`); membutuhkan ~`750 ms`
    /// sebelum hasil siap dibaca lewat `read_temperature`.
    pub fn start_conversion(&mut self) -> bool {
        if !self.reset() {
            return false;
        }
        self.write_byte(CMD_SKIP_ROM);
        self.write_byte(CMD_CONVERT_T);
        true
    }

    /// Membaca 9 byte *scratchpad* menggunakan `core::array::from_fn` lalu memvalidasi
    /// dan mengonversinya secara murni lewat `parse_scratchpad`.
    pub fn read_temperature(&mut self) -> Option<TemperatureReading> {
        if !self.reset() {
            return None;
        }
        self.write_byte(CMD_SKIP_ROM);
        self.write_byte(CMD_READ_SCRATCHPAD);

        let scratchpad: [u8; 9] = core::array::from_fn(|_| self.read_byte());
        parse_scratchpad(&scratchpad)
    }
}
