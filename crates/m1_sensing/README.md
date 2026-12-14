# `m1_sensing` — Soil Sensor Acquisition & Validation (Modul 1)

Crate Rust untuk tahap validasi, kalibrasi, peredaman *impulse noise*, dan deteksi kualitas data tanah pada sistem **Smart Soil IoT (Lahan Gambut)**. Mengimplementasikan trait kontrak `soil_contracts::ReadingValidator`.

## Arsitektur (*Functional Core, Thin Thread-Safe Shell*)

Seluruh logika domain ditulis secara **fungsional murni tanpa `mut`**, sedangkan isolasi state lintas-thread (`Mutex`) dipusatkan pada satu *Higher-Order Function* di lapisan *shell*:

| File | Peran | Ciri Functional Programming |
| :--- | :--- | :--- |
| `src/filter.rs` | Peredaman *impulse noise* berbasis statistik urutan (`median`, `trimmed_mean`, `apply_filter`). | 0 `mut`, *merge sort* rekursif imutabel (`f32::total_cmp`). |
| `src/calibration.rs` | Model `Linear` (`raw * gain + offset`), kalibrasi 2-titik (`from_two_points`), deteksi *drift*, dan rekalibrasi otomatis berbasis median (`auto_recalibrate_baseline`). | 0 `mut`, pembaruan imutabel (`..*self`, `with_offset_delta`). |
| `src/outlier.rs` | Validasi kualitas data 3 lapis berbasis **WMO-No. 8** & **ISMN (Dorigo et al., 2013)**: Gross Range Check (`PhysicalBounds` -> `Bad`), Step Check (`is_rate_spike` -> `Suspect`), dan Persistence Check (`is_stuck_sensor` -> `Suspect`). | 0 `mut`, iterasi fungsional (`flat_map`, `zip`, `then_some`, `all`). |
| `src/pipeline.rs` | Komposisi pipeline `RawReading -> validate_finite -> calibrate -> quality check -> filter -> SoilReading`, klasifikasi 3 tertil NPK (`classify_npk`), dan pemrosesan stream (`validate_stream`). | 0 `mut`, transisi state imutabel `DeviceState` & `try_fold`. |
| `src/lib.rs` | Implementasi `RangeValidator` (stateless) dan `SmartSoilValidator` (stateful `Send + Sync` per perangkat). | Satu-satunya `mut` diisolasi di HOF `SmartSoilValidator::update_device`. |

## Kalibrasi & Validasi

- **Kalibrasi Bawaan (`Calibration::default()`):** Memakai `Linear::IDENTITY` (`gain = 1.0`, `offset = 0.0`) karena firmware ESP32 (`firmware/`) sudah mengonversi kelima parameter ke satuan kontrak (`moisture_pct`, `temperature_c`, `npk_pct`, `ph`, `ec_ms_cm`).
- **Rekalibrasi 2-Titik & Otomatis:** Gunakan `SmartSoilValidator::recalibrate_device_two_point`, `recalibrate_device_from_reference`, atau `auto_recalibrate_device_baseline` saat sensor mengalami *drift* melebihi batas `RecalibrationConfig` (Moisture `5.0%`, Suhu `1.0 °C`, NPK `5.0%`, pH `0.3`, EC `0.2 mS/cm`).
- **Batas Fisik Tunggal (`PhysicalBounds::default()`):**
  - Kelembapan: `0.0..=100.0 %`
  - Suhu: `-10.0..=85.0 °C` (rentang akurasi ±0.5 °C Datasheet DS18B20)
  - NPK Komposit: `0.0..=100.0 %` (`< 33.33%` `TooLittle`, `33.33..=66.67%` `Ideal`, `> 66.67%` `TooMuch`)
  - pH: `0.0..=14.0`
  - EC: `0.0..=20.0 mS/cm`

## Pengujian & Pemeriksaan

```bash
cargo test -p m1_sensing
cargo clippy -p m1_sensing --all-targets -- -D warnings
cargo doc -p m1_sensing --no-deps
cargo fmt --all -- --check
```
