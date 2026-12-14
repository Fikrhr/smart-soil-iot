# `esp32-firmware` — Node Sensor Tanah Gambut ESP32 (`#![no_std]`)

Firmware *bare-metal* Rust (`#![no_std]`, `esp-hal`) untuk **Modul 1 (Soil Sensor Acquisition and Validation)** pada board **ESP32 DevKit V1 (30-Pin)**. Mengakuisisi 5 sensor tanah gambut, menyaring *noise* di *edge*, memverifikasi integritas data (CRC-8 & framing), lalu memancarkan **NDJSON** melalui USB Serial (`115200 bps`) sekaligus mengirim **HTTP/1.1 POST** lewat Wi-Fi STA ke Gateway Modul 2 (`POST /api/v1/m2/snapshot`).

## Peta Wiring & Pinout ESP32

| No | Sensor | Pin ESP32 | Antarmuka | Catu & Catatan Teknis |
| :--- | :--- | :--- | :--- | :--- |
| 1 | Soil Moisture (`DFRobot SEN0308`) | `GPIO34` (`D34`) | `ADC1` (11 dB) | `3.3V`. Kapasitif terbalik (`dry = 2820`, `wet = 0`), filter median 16 sampel. |
| 2 | Suhu Tanah (`DS18B20`) | `GPIO4` (`D4`) | 1-Wire (*open-drain*) | `3.3V`. Resolusi 12-bit (`0.0625 °C`), validasi CRC-8 (`0x8C`), `esp-rtos` diisolasi di `TIMG1` agar `TIMG0` LACT presisi. Disarankan resistor pull-up eksternal `4.7 kΩ` untuk deployment lapangan. |
| 3 | NPK Serial 3-Kabel | `GPIO16` (`RX2`) | `UART2` (`9600 bps`) | **`5V` saja**. Format ASCII 1-arah `*kode,nilai#` menghasilkan indeks kesuburan komposit (`0..=100%`, 3 kategori), bukan N/P/K terpisah. |
| 4 | pH Tanah + Modul DMS | `GPIO35` (`D35`), `GPIO13` (`D13`) | `ADC1` + Output *Active-LOW* | `3.3V`, common GND. Eksitasi `10 s` (`LOW`), diikuti *cooldown* `3 s` (`HIGH`) untuk mencegah polarisasi & elektrolisis probe. |
| 5 | Gravity TDS/EC V1.0 (`SEN0244`) | `GPIO32` (`D32`) | `ADC1` (11 dB) | `3.3V` (maks input `2.3V`, PCB tidak tahan air). 30 sampel (16× *oversampling*, *trimmed mean* 20%), kompensasi suhu `2%/°C` (ref `25 °C`, ISO 7888) dari DS18B20. |
| 6 | LED Indikator Siklus | `GPIO2` (`D2`) | Output Built-in | Biarkan tidak disambung kabel luar; menyala selama `Measuring` (10 dtk), mati selama `Cooldown` (3 dtk). |

> Seluruh sensor analog menggunakan **`ADC1`** (`GPIO32, 34, 35`) agar tetap berfungsi saat radio Wi-Fi aktif (Wi-Fi ESP32 memblokir `ADC2`). Pengiriman HTTP POST dijalankan di awal fase `Cooldown` agar lonjakan arus TX Wi-Fi tidak memengaruhi pembacaan ADC/1-Wire.

## Arsitektur Kode (*Functional Core, Imperative Shell*)

- `src/config.rs` — Konstanta kalibrasi sensor, durasi siklus (`10 s` ukur + `3 s` cooldown), dan konfigurasi Wi-Fi/HTTP *compile-time* (`option_env!`).
- `src/cycle.rs` — *Pure state machine* (`CycleState`, `Phase`, `step_cycle`) yang menghasilkan deskripsi aksi (`StepActions`) tanpa I/O.
- `src/filter.rs` — Statistik urutan `#![no_std]` berbasis *stack* (`median_u16`, `trimmed_mean_u16`).
- `src/sensors/` — Setiap sensor memisahkan fungsi konversi/parser/CRC murni (`raw_to_*`, `crc8`, `parse_scratchpad`, `FrameParser`, `TdsSampleBuffer`) dari driver hardware `esp-hal`.
- `src/protocol.rs` & `src/http.rs` — Serialisasi NDJSON dan HTTP/1.1 POST murni via `core::fmt::Display` (`ByteCounter`, `parse_ipv4`, `parse_http_status`).
- `src/wifi.rs` & `src/bin/main.rs` — *Imperative Shell* (`esp-radio` Wi-Fi STA + `smoltcp` DHCP/TCP + loop utama).

## Kalibrasi & Deployment

1. **Konfigurasi Kalibrasi:** Sesuaikan konstanta kalibrasi probe di `src/config.rs`:
   - `MOISTURE_DRY_RAW` / `MOISTURE_WET_RAW` (kalibrasi 2-titik udara kering & jenuh air)
   - `PH_SLOPE` / `PH_INTERCEPT` (regresi linear 2-titik buffer pH 4.0 & 7.0)
   - `TDS_ADC_OFFSET_V` (koreksi *deadzone* ADC terhadap multimeter) & `TDS_K_VALUE` (larutan standar EC)
2. **Konfigurasi Wi-Fi & Gateway M2:** Edit `firmware/.cargo/esp-config.toml` *(jangan pernah commit kredensial Wi-Fi asli ke Git)*:
   ```toml
   [env]
   WIFI_SSID = "NAMA_WIFI_2_4GHZ"
   WIFI_PASS = "PASSWORD_WIFI"
   M2_HOST   = "192.168.1.100"
   M2_PORT   = "8080"
   M2_PATH   = "/api/v1/m2/snapshot"
   DEVICE_ID = "esp32-gambut-01"
   ```
   *(Biarkan `WIFI_SSID = ""` untuk menjalankan mode USB Serial saja tanpa Wi-Fi. Pastikan jaringan Wi-Fi memakai pita **2.4 GHz WPA2 Personal** dan Firewall host mengizinkan port `8080`.)*
3. **Proteksi Lapangan:** Tempatkan board ESP32, modul DMS, dan papan sirkuit `SEN0244` di dalam kotak kedap air (*enclosure* IP65) dengan lubang kabel bersegel, beri jarak antar-probe 5–10 cm, dan gunakan *powerbank* 5V/adaptor stabil untuk mencegah *brownout* saat transmisi Wi-Fi.

## Build, Flash, & Verifikasi

Jalankan dari direktori `firmware/`:

```bash
cargo fmt -- --check
cargo clippy -- -D warnings
cargo doc --no-deps
cargo build
cargo run          # build + flash + buka serial monitor (tekan Ctrl+R jika belum muncul output)
```
