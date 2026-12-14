//! Anggota 4: Deteksi anomali agroekologi dan validasi fisik sensor.

use chrono::{DateTime, Duration, Utc};

use soil_contracts::{
    Anomaly, Confidence, Parameter, ReadingWindow, RiskKind, RiskLevel, RiskScore,
};

use crate::analytics::{ordered_finite_series, sort_by_key_pure};

type Series = Vec<(DateTime<Utc>, f32)>;

// ---------- validasi domain fisik ----------

/// Validasi rentang nilai fisik: kelembapan 0-100%, pH 0-14, EC non-negatif.
/// NaN dan infinity ditolak.
pub fn is_physically_valid(moisture: f32, ph: f32, ec: f32) -> bool {
    (0.0..=100.0).contains(&moisture) && (0.0..=14.0).contains(&ph) && ec.is_finite() && ec >= 0.0
}

// ---------- konfigurasi ambang (bisa diubah, bukan angka tertanam) ----------

#[derive(Debug, Clone)]
pub struct WaterloggingConfig {
    pub moisture_threshold_pct: f32,
    pub min_duration: Duration,
}

impl Default for WaterloggingConfig {
    /// Ambang bawaan genangan lahan gambut: kelembapan >= 85% VWC selama >= 30 menit.
    ///
    /// Referensi:
    /// - Agus & Subiksa (2008), *Lahan Gambut: Potensi untuk Pertanian dan Aspek Lingkungan*
    ///   (Balittanah & ICRAF) & Sajarwan, Jaya, & Banuwa (2021), *J. Tropical Soils* 26(1):
    ///   kadar air jenuh gambut berada di kisaran 80–88% sehingga >= 85% menandai kondisi jenuh.
    /// - Zhang et al. (2025), *Frontiers in Plant Science* (`PMC11866847`): dampak genangan
    ///   bergantung pada lamanya durasi; batas 30 menit ditetapkan tim sebagai peringatan dini
    ///   sekaligus penyaring lonjakan sesaat (*transient spike*).
    fn default() -> Self {
        Self {
            moisture_threshold_pct: 85.0,
            min_duration: Duration::minutes(30),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AcidShockConfig {
    /// Penurunan pH minimum antar dua sampel berurutan.
    pub min_drop: f32,
    /// Jarak waktu maksimum antar dua sampel agar dianggap "mendadak".
    pub max_interval: Duration,
}

impl Default for AcidShockConfig {
    /// Ambang bawaan *acid/alkaline shock*: perubahan pH >= 0.8 dalam <= 60 menit.
    ///
    /// Referensi:
    /// - Khaleel & Anderson (2025), *Soil pH & Base Saturation* (Iowa State University
    ///   Pressbooks): karena skala pH bersifat logaritmik dan tanah organik memiliki kapasitas
    ///   penyangga (*buffer capacity*) tinggi, pergeseran mendadak >= 0.8 unit dalam 60 menit
    ///   tidak wajar secara alami (angka batas 0.8 / 60 menit ditetapkan tim untuk kalibrasi
    ///   lapangan).
    fn default() -> Self {
        Self {
            min_drop: 0.8,
            max_interval: Duration::minutes(60),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SalinityConfig {
    pub ec_threshold_ms_cm: f32,
    pub min_consecutive: usize,
}

impl Default for SalinityConfig {
    /// Ambang bawaan stres salinitas: EC > 2.0 mS/cm pada minimal 2 sampel berturut-turut.
    ///
    /// Referensi:
    /// - Ayers & Westcot (1985), *Water Quality for Agriculture*, FAO Irrigation and Drainage
    ///   Paper No. 29 (Rev. 1) & El-Ramady et al. (2024), *Soil Systems* 8(1):11:
    ///   EC > 2.0 mS/cm (= dS/m) mulai menimbulkan hambatan osmotik pada tanaman sensitif hingga moderat.
    /// - Souza et al. (2026), *Sensors* 26(12):3896: konfirmasi pembacaan berturut-turut
    ///   mengurangi alarm palsu (nilai awal `min_consecutive = 2` ditetapkan tim).
    fn default() -> Self {
        Self {
            ec_threshold_ms_cm: 2.0,
            min_consecutive: 2,
        }
    }
}

// ---------- helper ----------

/// Deret satu parameter dari `ReadingWindow`: hanya data usable, nilai finite, dan terurut waktu
/// secara murni fungsional lewat `analytics::ordered_finite_series` (tanpa `mut` dan tanpa `BTreeMap`).
fn series_of(window: &ReadingWindow, p: Parameter) -> Series {
    ordered_finite_series(window, p)
}

#[derive(Debug, Clone, Copy)]
struct Run {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    count: usize,
    peak: f32,
}

/// Memperpanjang rentetan aktif atau memulai rentetan baru saat sampel memenuhi predikat.
fn extend_or_start_run(cur: Option<Run>, ts: DateTime<Utc>, value: f32) -> Run {
    match cur {
        Some(r) => Run {
            end: ts,
            count: r.count + 1,
            peak: r.peak.max(value),
            ..r
        },
        None => Run {
            start: ts,
            end: ts,
            count: 1,
            peak: value,
        },
    }
}

/// Menutup rentetan aktif (bila ada) dan memindahkannya ke daftar rentetan selesai.
fn flush_run(done: Vec<Run>, cur: Option<Run>) -> (Vec<Run>, Option<Run>) {
    match cur {
        Some(r) => (done.into_iter().chain([r]).collect(), None),
        None => (done, None),
    }
}

/// Cari rentetan sampel berurutan yang memenuhi syarat `pred`.
fn find_runs(series: &Series, pred: impl Fn(f32) -> bool) -> Vec<Run> {
    let (done, last) =
        series
            .iter()
            .fold((Vec::<Run>::new(), None::<Run>), |(done, cur), &(ts, v)| {
                if pred(v) {
                    (done, Some(extend_or_start_run(cur, ts, v)))
                } else {
                    flush_run(done, cur)
                }
            });
    done.into_iter().chain(last).collect()
}

// ---------- tiga detektor ----------

/// Membentuk objek `Anomaly` genangan dari satu rentetan kelembapan tinggi yang lolos durasi.
fn waterlogging_anomaly(r: Run, cfg: &WaterloggingConfig) -> Anomaly {
    let dur = r.end - r.start;
    let severity = if dur >= cfg.min_duration * 2 {
        RiskLevel::High
    } else {
        RiskLevel::Medium
    };
    Anomaly {
        ts: r.end,
        parameter: Parameter::Moisture,
        description: format!(
            "Genangan: kelembapan >= {:.0}% selama {} menit (puncak {:.1}%)",
            cfg.moisture_threshold_pct,
            dur.num_minutes(),
            r.peak
        ),
        severity,
    }
}

/// Kelembapan tinggi kontinu selama minimal `min_duration`.
pub fn detect_waterlogging(window: &ReadingWindow, cfg: &WaterloggingConfig) -> Vec<Anomaly> {
    let series = series_of(window, Parameter::Moisture);
    find_runs(&series, |v| v >= cfg.moisture_threshold_pct)
        .into_iter()
        .filter(|r| r.end - r.start >= cfg.min_duration)
        .map(|r| waterlogging_anomaly(r, cfg))
        .collect()
}

/// Mengevaluasi satu pasangan sampel bersebelahan `[(t0, p0), (t1, p1)]` untuk *acid shock*.
fn acid_shock_from_pair(pair: &[(DateTime<Utc>, f32)], cfg: &AcidShockConfig) -> Option<Anomaly> {
    let (t0, p0, t1, p1) = match pair {
        &[(t0, p0), (t1, p1)] => (t0, p0, t1, p1),
        _ => return None,
    };
    let drop = p0 - p1;
    if drop < cfg.min_drop || t1 - t0 > cfg.max_interval {
        return None;
    }

    let severity = if drop >= cfg.min_drop * 2.0 {
        RiskLevel::Critical
    } else {
        RiskLevel::High
    };
    Some(Anomaly {
        ts: t1,
        parameter: Parameter::Ph,
        description: format!("Acid shock: pH turun {drop:.2} (dari {p0:.2} ke {p1:.2})"),
        severity,
    })
}

/// Lonjakan keasaman mendadak: pH turun tajam antar dua sampel berdekatan.
///
/// Cara kerja iterator:
/// - `.windows(2)` menggeser jendela 2 elemen bersebelahan `[(t0, p0), (t1, p1)]`
///   di sepanjang deret waktu tanpa menyalin data.
/// - `.filter_map(...)` memetakan setiap pasangan melalui `acid_shock_from_pair` menjadi
///   `Some(Anomaly)` jika penurunan `p0 - p1 >= cfg.min_drop` dalam selang `<= cfg.max_interval`,
///   atau `None` untuk mengabaikan pasangan normal dalam satu lintasan fungsional.
pub fn detect_acid_shock(window: &ReadingWindow, cfg: &AcidShockConfig) -> Vec<Anomaly> {
    let series = series_of(window, Parameter::Ph);
    series
        .windows(2)
        .filter_map(|pair| acid_shock_from_pair(pair, cfg))
        .collect()
}

/// Mengevaluasi satu pasangan sampel bersebelahan `[(t0, p0), (t1, p1)]` untuk lonjakan pH naik mendadak
/// (mis. *over-liming* pada lahan gambut).
fn alkaline_shock_from_pair(
    pair: &[(DateTime<Utc>, f32)],
    cfg: &AcidShockConfig,
) -> Option<Anomaly> {
    let (t0, p0, t1, p1) = match pair {
        &[(t0, p0), (t1, p1)] => (t0, p0, t1, p1),
        _ => return None,
    };
    let rise = p1 - p0;
    if rise < cfg.min_drop || t1 - t0 > cfg.max_interval {
        return None;
    }

    let severity = if rise >= cfg.min_drop * 2.0 {
        RiskLevel::Critical
    } else {
        RiskLevel::High
    };
    Some(Anomaly {
        ts: t1,
        parameter: Parameter::Ph,
        description: format!("Alkaline shock: pH naik {rise:.2} (dari {p0:.2} ke {p1:.2})"),
        severity,
    })
}

/// Lonjakan kenaikan pH mendadak (mis. *over-liming*): pH naik tajam antar dua sampel berdekatan.
pub fn detect_alkaline_shock(window: &ReadingWindow, cfg: &AcidShockConfig) -> Vec<Anomaly> {
    let series = series_of(window, Parameter::Ph);
    series
        .windows(2)
        .filter_map(|pair| alkaline_shock_from_pair(pair, cfg))
        .collect()
}

/// Membentuk objek `Anomaly` stres salinitas dari satu rentetan EC tinggi yang lolos jumlah sampel.
fn salinity_anomaly(r: Run, cfg: &SalinityConfig) -> Anomaly {
    let severity = if r.peak >= cfg.ec_threshold_ms_cm * 1.5 {
        RiskLevel::High
    } else {
        RiskLevel::Medium
    };
    Anomaly {
        ts: r.end,
        parameter: Parameter::Ec,
        description: format!(
            "Stres salinitas: EC > {:.1} mS/cm pada {} sampel berturut-turut (puncak {:.2})",
            cfg.ec_threshold_ms_cm, r.count, r.peak
        ),
        severity,
    }
}

/// EC di atas ambang toleransi selama minimal `min_consecutive` sampel berturut-turut.
///
/// Penentuan tingkat keparahan (`* 1.5`):
/// - Pada konfigurasi bawaan (`ec_threshold_ms_cm = 2.0 mS/cm`), pengali `1.5` menghasilkan
///   batas eskalasi `3.0 mS/cm` untuk `RiskLevel::High`.
/// - Referensi: Ayers & Westcot (1985), FAO Irrigation and Drainage Paper No. 29 (Rev. 1),
///   Tabel 1 — EC 0.7–3.0 mS/cm diklasifikasikan sebagai pembatasan ringan–sedang (*slight to
///   moderate*) dan EC >= 3.0 mS/cm sebagai pembatasan berat (*severe salinity restriction*).
pub fn detect_salinity_stress(window: &ReadingWindow, cfg: &SalinityConfig) -> Vec<Anomaly> {
    let series = series_of(window, Parameter::Ec);
    find_runs(&series, |v| v > cfg.ec_threshold_ms_cm)
        .into_iter()
        .filter(|r| r.count >= cfg.min_consecutive)
        .map(|r| salinity_anomaly(r, cfg))
        .collect()
}

/// Deteksi semua anomali pada satu `ReadingWindow` (wadah kumpulan bacaan sensor milik
/// satu petak pada rentang waktu `from..to`, dipanggil oleh `pipeline::process_soil_pipeline`).
///
/// Hasil dari empat detektor digabung lalu diurutkan stabil menurut waktu menggunakan
/// `sort_by_key_pure` (merge sort rekursif murni tanpa `mut` dan tanpa `BTreeMap`,
/// sehingga urutan antar-detektor tetap terjaga bila timestamp identik).
pub fn detect_anomalies(window: &ReadingWindow) -> Vec<Anomaly> {
    let ph_cfg = AcidShockConfig::default();
    let combined: Vec<Anomaly> = detect_waterlogging(window, &WaterloggingConfig::default())
        .into_iter()
        .chain(detect_acid_shock(window, &ph_cfg))
        .chain(detect_alkaline_shock(window, &ph_cfg))
        .chain(detect_salinity_stress(window, &SalinityConfig::default()))
        .collect();
    sort_by_key_pure(&combined, &|a| a.ts)
}

// ---------- skor risiko ----------

/// Rata-rata parameter pada jendela data, masukan untuk skor risiko.
/// `mean_ph` dan `mean_ec` bernilai `None` bila parameternya tidak tersedia.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RiskInputs {
    pub mean_moisture: f32,
    pub mean_ph: Option<f32>,
    pub mean_ec: Option<f32>,
}

/// Ambang skor risiko pH dan EC untuk lahan gambut (bisa diubah, bukan angka tertanam).
#[derive(Debug, Clone)]
pub struct RiskConfig {
    /// Batas bawah rentang pH yang wajar.
    pub ph_ideal_min: f32,
    /// Batas atas rentang pH yang wajar.
    pub ph_ideal_max: f32,
    /// Simpangan pH di luar rentang yang dihitung sebagai skor 1.0.
    pub ph_scale: f32,
    /// Batas atas EC (mS/cm) yang masih wajar.
    pub ec_ideal_max: f32,
    /// Kelebihan EC di atas batas yang dihitung sebagai skor 1.0.
    pub ec_scale: f32,
}

impl Default for RiskConfig {
    /// Ambang risiko bawaan untuk baseline lahan gambut tropis.
    ///
    /// Referensi:
    /// - `ph_ideal_min: 3.5`, `ph_ideal_max: 5.5`: Agus & Subiksa (2008), *Lahan Gambut:
    ///   Potensi untuk Pertanian dan Aspek Lingkungan* (Balittanah & ICRAF) — pH alami
    ///   gambut tropis Indonesia berkisar 3.0–5.0, dan rentang 3.5–5.5 dipakai sebagai
    ///   baseline operasional budidaya gambut agar pengapuran tidak berlebihan.
    /// - `ph_scale: 1.0`: deviasi 1.0 unit pH (perubahan 10x aktivitas H⁺ pada skala logaritmik;
    ///   Khaleel & Anderson, 2025, Iowa State University Pressbooks) dipetakan ke skor risiko `1.0`.
    /// - `ec_ideal_max: 1.0`, `ec_scale: 2.0`: Ayers & Westcot (1985), FAO-29 & Behera et al.
    ///   (2022), *Frontiers in Plant Science* — EC <= 1.0 mS/cm aman bagi tanaman sensitif,
    ///   sedangkan kelebihan +2.0 mS/cm (mencapai 3.0 mS/cm) masuk pembatasan salinitas berat
    ///   (skor risiko `1.0`).
    fn default() -> Self {
        Self {
            ph_ideal_min: 3.5,
            ph_ideal_max: 5.5,
            ph_scale: 1.0,
            ec_ideal_max: 1.0,
            ec_scale: 2.0,
        }
    }
}

/// Memetakan skor risiko ternormalisasi `[0.0, 1.0]` ke 4 tingkat keparahan.
///
/// Referensi & kalibrasi:
/// - Pengelompokan skor risiko numerik `[0.0, 1.0]` ke 4 tingkat keparahan (*Low*, *Medium*,
///   *High*, *Critical*; Krisper, 2021, arXiv:2103.05440) dengan batas kalibrasi operasional M4:
///   - `>= 0.85` -> `Critical` (mendekati/melewati batas kritis penuh)
///   - `>= 0.60` -> `High` (deviasi signifikan, perlu tindakan segera)
///   - `>= 0.30` -> `Medium` (deviasi awal, perlu pemantauan)
///   - `< 0.30`  -> `Low` (kondisi relatif aman)
fn risk_level(score: f32) -> RiskLevel {
    if score >= 0.85 {
        RiskLevel::Critical
    } else if score >= 0.6 {
        RiskLevel::High
    } else if score >= 0.3 {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    }
}

fn make_score(kind: RiskKind, raw: f32, confidence: Confidence) -> RiskScore {
    let score = raw.clamp(0.0, 1.0);
    RiskScore {
        kind,
        score,
        level: risk_level(score),
        confidence,
    }
}

/// Skor risiko lengkap: Waterlogging, Dryness, serta PhShift dan EcAnomaly
/// (dua terakhir hanya dihitung bila rata-ratanya tersedia).
///
/// Referensi rumus normalisasi kelembapan (Agus & Subiksa, 2008; FAO-56; fungsi skor linear
/// 0–1 diadaptasi dari Comakli & Turgut, 2021, *Soil & Water Research* 16(4); pembanding
/// ambang kering gambut pada Kartiwa et al., 2026, *Fire* 9(1):24):
/// - Rentang aman kelembapan ditetapkan `45%–75%` VWC (skor risiko `0.0`).
/// - `wet = (mean_moisture - 75.0) / 20.0`: meningkat linear dari `0.0` pada 75% hingga
///   jenuh kritis `1.0` pada 95% VWC (`75 + 20`), lalu dibatasi `[0.0, 1.0]` oleh `make_score`.
/// - `dry = -(mean_moisture - 45.0) / 25.0`: meningkat linear dari `0.0` pada 45% hingga
///   kekeringan kritis `1.0` pada 20% VWC (`45 - 25`, mendekati risiko *irreversible drying*
///   pada tanah gambut).
///
/// Catatan gaya fungsional (`.chain(ph_risk).chain(ec_risk)`):
/// Di Rust, `Option<T>` mengimplementasikan `IntoIterator` (0 elemen jika `None`, 1 elemen
/// jika `Some`). Dua pemanggilan `.chain(...)` menggabungkan risiko pH dan EC yang bersifat
/// opsional ke array `[Waterlogging, Dryness]` secara murni tanpa mutasi `Vec::push`.
pub fn evaluate_risks_with(
    inputs: &RiskInputs,
    confidence: Confidence,
    cfg: &RiskConfig,
) -> Vec<RiskScore> {
    let wet = (inputs.mean_moisture - 75.0) / 20.0;
    let dry = -(inputs.mean_moisture - 45.0) / 25.0;
    let ph_risk = inputs.mean_ph.map(|ph| {
        let deviation = (cfg.ph_ideal_min - ph).max(ph - cfg.ph_ideal_max).max(0.0);
        make_score(RiskKind::PhShift, deviation / cfg.ph_scale, confidence)
    });
    let ec_risk = inputs.mean_ec.map(|ec| {
        let excess = (ec - cfg.ec_ideal_max).max(0.0);
        make_score(RiskKind::EcAnomaly, excess / cfg.ec_scale, confidence)
    });
    [
        make_score(RiskKind::Waterlogging, wet, confidence),
        make_score(RiskKind::Dryness, dry, confidence),
    ]
    .into_iter()
    .chain(ph_risk)
    .chain(ec_risk)
    .collect()
}

/// Skor risiko lengkap dengan ambang bawaan.
pub fn evaluate_risks_full(inputs: &RiskInputs, confidence: Confidence) -> Vec<RiskScore> {
    evaluate_risks_with(inputs, confidence, &RiskConfig::default())
}

/// Versi lama (hanya kelembapan), dipertahankan agar pemanggil lain tidak rusak.
pub fn evaluate_risks(mean_moisture: f32, confidence: Confidence) -> Vec<RiskScore> {
    evaluate_risks_full(
        &RiskInputs {
            mean_moisture,
            mean_ph: None,
            mean_ec: None,
        },
        confidence,
    )
}

#[cfg(test)]
#[path = "anomaly_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "anomaly_risk_tests.rs"]
mod risk_tests;
