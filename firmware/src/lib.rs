//! Firmware ESP32 (`#![no_std]`) untuk Modul 1 Smart Soil IoT (5 sensor tanah gambut).
//!
//! Arsitektur *Functional Core, Imperative Shell*:
//! - `config`: konstanta kalibrasi, pewaktuan sensor, dan konfigurasi Wi-Fi/HTTP.
//! - `cycle`: mesin status murni (*pure state machine*) penjadwalan siklus ukur & cooldown.
//! - `filter`: peredaman noise berbasis statistik urutan (`median_u16`, `trimmed_mean_u16`).
//! - `protocol`: serialisasi NDJSON murni melalui `core::fmt::Display` terpisah dari I/O cetak.
//! - `http`: pembentuk permintaan HTTP/1.1 POST dan parser status respons murni.
//! - `wifi`: klien jaringan Wi-Fi STA + `smoltcp` TCP/DHCP (*Imperative Shell*).
//! - `sensors`: pemisahan fungsi konversi/parser murni dari driver perangkat keras `esp-hal`.

#![no_std]

extern crate alloc;

pub mod config;
pub mod cycle;
pub mod filter;
pub mod http;
pub mod protocol;
pub mod sensors;
pub mod wifi;
