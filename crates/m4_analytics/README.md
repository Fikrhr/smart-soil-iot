# m4_analytics

**M4 - Soil Analytics & Decision Support (tanpa deep learning)**. Milik Kelompok 4.

Seluruh logika analitik dibangun dengan pendekatan **komputasi fungsional murni** (deterministik, tanpa efek samping, tanpa mutasi input) dan terintegrasi ke *host* melalui trait `Analyzer` (sebagai `Plugin`) dari `soil_contracts`.

---

## Daftar Fitur Utama (*Feature List*)

1. **Klasifikasi Kondisi Tanah (*Soil-Condition Classification*)**
   - **Indeks Kualitas Tanah (SQI, `src/analytics/sqi.rs`)**: menghitung sub-skor kelembapan, pH, dan EC (`0–100`) serta skor komposit berbobot ke dalam 4 kelas mutu (`Excellent`, `Good`, `Moderate`, `Critical`).
   - **Evaluasi Skor Risiko (`src/analytics/anomaly.rs`)**: normalisasi risiko `Waterlogging`, `Dryness`, `PhShift`, dan `EcAnomaly` (`0.0–1.0`) beserta kategori tingkat keparahan (`Low`, `Medium`, `High`, `Critical`).
   - **Deteksi Anomali Agroekologi (`src/analytics/anomaly.rs`)**: deteksi genangan berkepanjangan (*waterlogging*), perubahan pH mendadak (turun *acid shock* & naik *alkaline shock*), dan stres salinitas berturut-turut (*salinity stress*).

2. **Analisis & Prediksi Tren + Prakiraan Masa Depan (*Trend Prediction & Multi-Horizon Forecasting*)**
   - **Statistik & Pemulusan (`src/analytics/statistics.rs`)**: *mean*, *variance*, *standard deviation*, *Simple Moving Average* (SMA), dan *Exponential Moving Average* (EMA).
   - **Regresi Tren Multi-Parameter (`src/analytics/trends.rs`)**: regresi linear OLS (`slope_per_hour`, `drying_rate_regression`) serta klasifikasi arah tren (`Rising`, `Falling`, `Stable`) per parameter (`Moisture`, `Ph`, `Ec`, `Temperature`, `Npk`).
   - **Prakiraan Kondisi Tanah Multi-Horizon (`src/analytics/forecast.rs`)**: proyeksi kondisi tanah ke depan (`+3`, `+6`, `+12`, `+24` jam) mencakup nilai prediksi + pita ketidakpastian, prediksi SQI & risiko masa depan, peluruhan *confidence* (*confidence decay*), serta estimasi waktu menuju ambang kritis (*Time-to-Threshold / ETA*).

3. **Rekomendasi Irigasi & Pembenahan Tanah (*Irrigation & Soil Amendment DSS*)**
   - **Rekomendasi Irigasi (`src/decision/irrigation.rs`)**: menghitung defisit air zona perakaran (`L/m²`) dan durasi penyiraman yang disarankan (menit) berdasarkan kelembapan aktual, target kapasitas lapang, kedalaman akar, dan debit emitter.
   - **Rekomendasi Pembenahan Tanah / Ameliorasi (`src/decision/amendment.rs`)**: menghitung dosis kapur dolomit (`g/m²`) untuk tanah terlalu masam atau belerang elemental (`g/m²`) untuk tanah terlalu basa sesuai tekstur tanah (`Sandy`, `Loamy`, `Clayey`).
   - **Orkestrasi Pipeline & Presentasi (`src/pipeline.rs`, `src/decision/mod.rs`, `src/presentation.rs`)**: menggabungkan analitik menjadi `AnalysisResult` dan `Prescription` siap pakai.

---

## Integrasi & Sinkronisasi Lintas Modul (M3, M5, & Orchestrator)

Sesuai spesifikasi `pbl-fp-2026` dan `docs/architecture.md`, `m4_analytics` berinteraksi melalui `soil_contracts` dengan **Modul 3** (*Soil Data Platform & Web Dashboard*), **Modul 5** (*Plant-Specific Expert System*, `RuleEvaluator`), dan **Orchestrator** (`apps/soil_server` / aktuasi) pada kontrak data berikut:

| Kontrak Data | Asal | Peran & Kebutuhan Sinkronisasi |
|---|---|---|
| `ReadingWindow` | `soil_contracts` | Masukan utama untuk `ThresholdAnalyzer::analyze`, `decision::prescribe`, dan `analytics::forecast::forecast_soil`. M3 / *host* memastikan `plot_id`, rentang `from..to`, dan deret parameter (`Moisture`, `Ph`, `Ec`, `Temperature`, `Npk`) terisi dalam satuan baku (`%`, pH `0–14`, `mS/cm`, `°C`, `%`). |
| `AnalysisResult` | `soil_contracts` | Keluaran utama trait `Analyzer::analyze` (berisi `risks`, `anomalies`, `trends`, `sample_count`, dan `provenance.inputs` yang memuat ringkasan rata-rata, SQI, serta prakiraan 12 jam). Dipakai **Modul 5** untuk evaluasi aturan pakar spesifik tanaman dan **Modul 3** untuk tampilan analitik & peringatan dini. |
| `Prescription` | `m4_analytics::decision` | Keluaran `decision::prescribe(&window, &DecisionConfig)` berisi `Option<IrrigationRecommendation>` (volume `L/m²` & durasi menit), `Option<AmendmentAction>` (dosis kapur/belerang `g/m²`), serta `confidence` & `provenance` deterministik. Perlu disepakati apakah diekspos ke `soil_contracts` bila **Orchestrator** / **Modul 5** ingin mengonsumsinya langsung. |
| `SoilForecastReport` | `m4_analytics::analytics::forecast` | Keluaran `forecast_soil` / `forecast_soil_with` berisi prakiraan per horizon (`+3j/+6j/+12j/+24j`) dan `threshold_etas` (perkiraan jam menuju ambang kering/genangan). Perlu sinkronisasi skema serialisasi bila **Modul 3** menampilkan kartu prakiraan multi-horizon di dashboard. |

> **Catatan Konfigurasi Tanah:** `RiskConfig` memakai pH wajar `3.0–5.0` dan batas skor kelembapan dari referensi di bawah. `SqiConfig` dan `AmendmentConfig::peatland()` masih memakai baseline operasional tim `pH 3.5–5.5`, sedangkan `AmendmentConfig::default()` mempertahankan contoh **tanah mineral lempung** (`pH 6.0–6.8`). Untuk profil ameliorasi lain, gunakan `AmendmentConfig::for_texture(...)`.

---

## Referensi Ilmiah Utama

- **Agus, F. & Subiksa, I. G. M. (2008).** *Lahan Gambut: Potensi untuk Pertanian dan Aspek Lingkungan*. Balittanah & ICRAF, Bogor. (Latar belakang lahan gambut: pH alami 3–5, genangan, dan kering tak balik. Rentang operasional 3.5–5.5 bukan kutipan buku ini).
- **Allen, R. G., Pereira, L. S., Raes, D., & Smith, M. (1998).** *Crop Evapotranspiration*, FAO Irrigation and Drainage Paper No. 56. (Neraca air zona perakaran, konversi `1 mm = 1 L/m²`, kedalaman akar efektif).
- **Ayers, R. S. & Westcot, D. W. (1985).** *Water Quality for Agriculture*, FAO Irrigation and Drainage Paper No. 29 (Rev. 1). (Ambang salinitas EC `1.0 / 2.0 / 3.0 mS/cm`).
- **Andrews, S. S., Karlen, D. L., & Cambardella, C. A. (2004).** *The Soil Management Assessment Framework (SMAF)*, SSSAJ 68(6), 1945–1962; **Karlen et al. (2003)**, *Geoderma* 114. (Fungsi sub-skor 0–100 dan SQI berbobot).
- **Brady, N. C. & Weil, R. R. (2016).** *The Nature and Properties of Soils* (15th ed.); **Havlin et al. (2014).** *Soil Fertility and Fertilizers* (8th ed.). (Skala logaritmik pH, kapasitas sangga tekstur tanah, dosis kapur dolomit & belerang elemental).
- **Hyndman, R. J. & Athanasopoulos, G. (2021).** *Forecasting: Principles and Practice* (3rd ed.). (Regresi tren OLS, EMA, dan pelebaran margin ketidakpastian proporsional `√h`).


### Referensi tambahan: deteksi anomali dan skor risiko (`analytics/anomaly.rs`)

Ditambahkan Anggota 4 (13 Des 2026). Batas parameter mengacu ke jurnal, sedangkan aturan pengolahan
(durasi, jumlah bacaan, label risiko) ditetapkan tim sebagai nilai awal dan akan dikalibrasi di tanah gambut.
Hanya Kartiwa dkk. (2026) yang sudah dicek langsung ke artikelnya. Sumber lain dicek lewat ringkasan dan perlu
dibuka ulang sebelum dikutip.

**Batas parameter**

- **Manalu, Sabrina & Sari (2024).** *E3S Web of Conferences* 519. pH gambut 3 sampai 5. Rentang pH wajar skor `PhShift`. https://www.e3s-conferences.org/articles/e3sconf/pdf/2024/49/e3sconf_talenta2024_03009.pdf
- **Kartiwa dkk. (2026).** *Fire* 9(1):24. Ambang risiko kebakaran rendah 37,4% dan tinggi 32,2% (volume). Skor `Dryness` 0 sampai 1. https://www.mdpi.com/2571-6255/9/1/24
- **Sajarwan, Jaya & Banuwa (2021).** *Journal of Tropical Soils* 26(1). Kadar air jenuh gambut Sebangau 79,9 sampai 87,9% volume (Tabel 2). Skor `Waterlogging` 0 sampai 1 dan ambang detektor 85%. https://pdfs.semanticscholar.org/d4cb/b8cef49d45245f27e815729a69efd4b34178.pdf
- **Behera dkk. (2021).** *Frontiers in Plant Science*. Sayuran peka garam mulai 1 sampai 2,5 dS/m. Awal skor `EcAnomaly` 1,0. https://www.frontiersin.org/journals/plant-science/articles/10.3389/fpls.2021.787292/full
- **El-Ramady dkk. (2024).** *Soil Systems* 8(1):11. Jagung turun cepat di sekitar ECe 2 dS/m (ambang detektor 2,0); tanah salin ECe > 4 dS/m (skor `EcAnomaly` penuh). https://www.mdpi.com/2571-8789/8/1/11
- **Comakli, E. & Turgut, B. (2021).** *Soil & Water Research* 16(4). Fungsi skor linear 0 sampai 1 (Tabel 6). Dasar bentuk rumus skor risiko, arahnya dibalik (1 = paling berisiko). Dukungan: sedang. https://swr.agriculturejournals.cz/pdfs/swr/2021/04/05.pdf

**Teori aturan pengolahan (angka persisnya ditetapkan tim)**

- **Genangan harus bertahan 30 menit.** Dampak genangan bergantung pada lamanya. Literatur menghitung dalam hari, jadi 30 menit adalah peringatan dini. Zhang dkk. (2025), *Frontiers in Plant Science*. https://pmc.ncbi.nlm.nih.gov/articles/PMC11866847/
- **pH berubah 0,8 dalam 60 menit.** Tanah organik punya daya sangga (buffer) pH, sehingga perubahan besar dan cepat tidak wajar. Khaleel & Anderson (2025), *Soil pH*, Iowa State University. https://iastate.pressbooks.pub/isudp-2025-201/chapter/ph-base-saturation/
- **Garam tinggi 2 bacaan berturut-turut.** Konfirmasi beberapa bacaan mengurangi alarm palsu. Souza dkk. (2026), *Sensors* 26(12), studi turbin angin yang menyarankan sekitar 3 sampai 5 bacaan. https://www.mdpi.com/1424-8220/26/12/3896
- **Label risiko 0,30 / 0,60 / 0,85.** Skor angka dikelompokkan menjadi tingkat risiko. Krisper (2021), arXiv 2103.05440 (pracetak). https://arxiv.org/pdf/2103.05440

**Ditetapkan tim (belum ada sumber):** `ph_scale` 1,0, durasi genangan 30 menit, perubahan pH 0,8 dalam
60 menit, garam tinggi 2 bacaan berturut-turut, pengali tingkat keparahan (1,5 dan 2), dan batas label
0,30 / 0,60 / 0,85. Pemakaian angka dari sumber sebagai batas skor adalah tafsiran tim. EC sumber diukur dari
ekstrak tanah jenuh (ECe), jadi satuan sensor kelembapan dan EC perlu dikonfirmasi ke M1.

---

## Aturan Pengembangan

- Hanya bergantung pada `soil_contracts` (jangan import crate modul lain).
- Tiap fitur harus punya tes dan dicatat di `docs/verification-matrix.md`.
- Perubahan kontrak lintas modul: ajukan PR ke `crates/soil_contracts`, review oleh lead.
- Rencana modul: `docs/modules/`.

## Menjalankan Tes & Linter

```bash
cargo test -p m4_analytics
cargo clippy -p m4_analytics --all-targets
```
