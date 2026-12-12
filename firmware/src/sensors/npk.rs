//! Sensor NPK Serial 3-kabel pada `UART2` (`GPIO16 / RX2`, `9600 bps`).
//!
//! Memisahkan **Functional Core** (`parse_packet` dan mesin status imutabel `FrameParser`)
//! dari **Imperative Shell** (`NpkSensor::poll` yang menguras FIFO `UART2`).

use esp_hal::Blocking;
use esp_hal::time::{Duration, Instant};
use esp_hal::uart::Uart;

use crate::config::NPK_TIMEOUT_MS;

/// Kapasitas maksimum payload di dalam satu bingkai serial `*kode,nilai#`.
const MAX_FRAME_LEN: usize = 32;

/// Hasil pembacaan indeks kesuburan NPK komposit dari modul NPK serial.
///
/// Catatan keterbatasan perangkat keras:
/// Sensor NPK serial 3-kabel yang digunakan secara fisik memancarkan **satu indeks kesuburan
/// komposit** dalam format ASCII `*kode,nilai#` (`kode` 1–3 untuk kategori tingkat nutrisi
/// gabungan dan `nilai` `0..100` sebagai skor di dalam kategori tersebut), bukan kadar
/// Nitrogen (N), Fosfor (P), dan Kalium (K) secara terpisah dalam mg/kg.
#[derive(Clone, Copy)]
pub struct NpkReading {
    /// Kode kategori mentah dari sensor (`1 = too_little`, `2 = ideal`, `3 = too_much`).
    pub category_code: u8,
    /// Label kategori yang sesuai dengan `category_code`.
    pub category: &'static str,
    /// Indeks NPK komposit ternormalisasi pada rentang kontrak `0.0..=100.0%`.
    pub npk_pct: f32,
}

/// Parsing murni paket serial NPK `*kode,nilai#` ke skala persentase kontrak `0.0..=100.0%`.
///
/// Rumus normalisasi (*min-max linear scaling* dari 3 zona sama lebar `0..300` ke `0..100%`):
/// - `kode ≈ 1` (`0.5..1.5`): `category = "too_little"`, `base = 0.0`   → `0.0..=33.33%`
/// - `kode ≈ 2` (`1.5..2.5`): `category = "ideal"`,      `base = 100.0` → `33.33..=66.67%`
/// - `kode ≈ 3` (`2.5..3.5`): `category = "too_much"`,   `base = 200.0` → `66.67..=100.0%`
/// - `npk_pct = clamp((base + value) / 3.0, 0.0, 100.0)`
///
/// Menggunakan jendela toleransi ±0.5 di sekitar bilangan bulat `1, 2, 3` untuk mengakomodasi
/// keluaran modul sensor yang kadang mengirim angka desimal seperti `2.0`.
pub fn parse_packet(packet: &str) -> Option<NpkReading> {
    let (raw_code, raw_val) = packet.split_once(',')?;
    let code_f: f32 = raw_code.trim().parse().ok()?;
    let value: f32 = raw_val.trim().parse().ok()?;

    if !code_f.is_finite() || !value.is_finite() || !(0.0..=100.0).contains(&value) {
        return None;
    }

    let (category_code, category, base) = if (0.5..1.5).contains(&code_f) {
        (1, "too_little", 0.0)
    } else if (1.5..2.5).contains(&code_f) {
        (2, "ideal", 100.0)
    } else if (2.5..3.5).contains(&code_f) {
        (3, "too_much", 200.0)
    } else {
        return None;
    };

    let npk_pct = ((base + value) / 3.0).clamp(0.0, 100.0);
    Some(NpkReading {
        category_code,
        category,
        npk_pct,
    })
}

/// Mesin status murni (*pure immutable state machine*) untuk merakit aliran byte UART
/// menjadi bingkai paket `*...#` tanpa efek samping I/O.
#[derive(Clone, Copy)]
pub enum FrameParser {
    /// Menunggu karakter pembuka bingkai `b'*'`.
    Idle,
    /// Sedang mengumpulkan payload byte hingga karakter penutup `b'#'`.
    Collecting {
        /// Penyangga byte bingkai sementara berukuran tetap (`32` byte).
        buf: [u8; MAX_FRAME_LEN],
        /// Jumlah byte valid yang sudah terkumpul pada `buf`.
        len: usize,
    },
}

impl FrameParser {
    /// Mengembalikan state awal parser (`FrameParser::Idle`).
    pub const fn new() -> Self {
        Self::Idle
    }

    /// Transisi murni per satu byte UART: `(state_lama, byte) -> (state_baru, Option<NpkReading>)`.
    ///
    /// - `b'*'`: memulai bingkai baru secara bersih.
    /// - `b'#'`: menutup bingkai, mem-parsing UTF-8 lewat `parse_packet`, dan kembali ke `Idle`.
    /// - Byte lain saat `Collecting`: menambahkan byte secara imutabel (atau mereset ke `Idle`
    ///   bila melebihi kapasitas `MAX_FRAME_LEN`).
    pub fn feed(self, byte: u8) -> (Self, Option<NpkReading>) {
        match (self, byte) {
            (_, b'*') => (
                Self::Collecting {
                    buf: [0u8; MAX_FRAME_LEN],
                    len: 0,
                },
                None,
            ),
            (Self::Collecting { buf, len }, b'#') => {
                let parsed = core::str::from_utf8(&buf[..len])
                    .ok()
                    .and_then(parse_packet);
                (Self::Idle, parsed)
            }
            (Self::Collecting { buf, len }, b) if len < MAX_FRAME_LEN => {
                let next_buf = core::array::from_fn(|i| if i == len { b } else { buf[i] });
                (
                    Self::Collecting {
                        buf: next_buf,
                        len: len + 1,
                    },
                    None,
                )
            }
            _ => (Self::Idle, None),
        }
    }
}

impl Default for FrameParser {
    /// Mengembalikan `FrameParser::Idle`.
    fn default() -> Self {
        Self::new()
    }
}

/// Driver perangkat keras (*Imperative Shell*) untuk menerima aliran data serial sensor NPK.
pub struct NpkSensor<'d> {
    uart: Uart<'d, Blocking>,
    parser: FrameParser,
    latest: Option<(NpkReading, Instant)>,
}

impl<'d> NpkSensor<'d> {
    /// Menginisialisasi driver `NpkSensor` dengan peripheral `UART2` dan `FrameParser` kosong.
    pub fn new(uart: Uart<'d, Blocking>) -> Self {
        Self {
            uart,
            parser: FrameParser::new(),
            latest: None,
        }
    }

    /// Menguras seluruh byte yang tersedia pada FIFO `UART2` secara *non-blocking*.
    ///
    /// **Mengapa `poll()` diperlukan?**
    /// Sensor NPK mengirimkan paket `*kode,nilai#` secara asinkron/berkala pada `9600 bps`.
    /// FIFO UART2 ESP32 berkapasitas terbatas; tanpa pengurasan rutin di setiap iterasi loop,
    /// byte akan tertimpa (*FIFO overflow*) dan bingkai menjadi terpotong. Setiap byte diteruskan
    /// ke fungsi transisi murni `FrameParser::feed` untuk merakit dan mem-parsing paket.
    pub fn poll(&mut self) {
        while self.uart.read_ready() {
            let mut byte = [0u8; 1];
            if let Ok(1) = self.uart.read(&mut byte) {
                let (next_parser, reading) = self.parser.feed(byte[0]);
                self.parser = next_parser;
                if let Some(valid) = reading {
                    self.latest = Some((valid, Instant::now()));
                }
            } else {
                break;
            }
        }
    }

    /// Mengembalikan pembacaan NPK terbaru jika usianya belum melampaui `NPK_TIMEOUT_MS` (`3 detik`).
    pub fn latest_fresh(&self) -> Option<NpkReading> {
        let (reading, ts) = self.latest?;
        if ts.elapsed() <= Duration::from_millis(NPK_TIMEOUT_MS) {
            Some(reading)
        } else {
            None
        }
    }
}
