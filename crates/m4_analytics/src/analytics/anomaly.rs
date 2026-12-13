//! Anggota 4: Deteksi anomali agroekologi dan validasi fisik sensor.

use chrono::{DateTime, Duration, Utc};

use soil_contracts::{
    Anomaly, Confidence, Parameter, ReadingWindow, RiskKind, RiskLevel, RiskScore,
};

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
    /// Ambang bawaan genangan: kelembapan >= 85% volume selama >= 30 menit.
    ///
    /// - 85%: Sajarwan dkk. (2021), J. Trop. Soils 26(1): kadar air jenuh gambut 79.9-87.9%.
    /// - 30 menit: ketetapan tim. Dasar konsep lama genangan: Zhang dkk. (2025).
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
    /// Ambang bawaan perubahan pH mendadak: >= 0.8 dalam <= 60 menit.
    ///
    /// Angka 0.8 dan 60 menit ketetapan tim. Dasar konsep daya sangga dan skala log pH:
    /// Khaleel & Anderson (2025), Soil pH.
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
    /// - 2.0 mS/cm: El-Ramady dkk. (2024), Soil Systems 8(1):11 (jagung, ECe).
    /// - 2 sampel: ketetapan tim. Dasar konsep konfirmasi beruntun: Souza dkk. (2026).
    fn default() -> Self {
        Self {
            ec_threshold_ms_cm: 2.0,
            min_consecutive: 2,
        }
    }
}

// ---------- helper ----------

/// Deret satu parameter dari `ReadingWindow`: hanya data usable, nilai finite, dan terurut waktu.
///
/// Nilai non-finite dibuang lewat `.filter(...)`, lalu `Vec` lokal diurutkan dengan
/// `sort_by_key` (*stable sort* bawaan Rust sehingga urutan asli untuk timestamp yang sama
/// tetap terjaga tanpa perlu `BTreeMap` maupun dua kali `.into_iter()`).
fn series_of(window: &ReadingWindow, p: Parameter) -> Series {
    let mut series: Series = window
        .series(p)
        .into_iter()
        .filter(|(_, v)| v.is_finite())
        .collect();
    series.sort_by_key(|&(ts, _)| ts);
    series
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
/// Pengali `1.5` (High mulai 3.0 mS/cm pada konfigurasi bawaan) adalah ketetapan tim.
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
/// Hasil dari empat detektor digabung lalu diurutkan menurut waktu dengan `sort_by_key`
/// (*stable sort*, sehingga urutan antar-detektor tetap terjaga bila timestamp identik
/// tanpa perlu alokasi `BTreeMap`).
pub fn detect_anomalies(window: &ReadingWindow) -> Vec<Anomaly> {
    let ph_cfg = AcidShockConfig::default();
    let mut anomalies: Vec<Anomaly> = detect_waterlogging(window, &WaterloggingConfig::default())
        .into_iter()
        .chain(detect_acid_shock(window, &ph_cfg))
        .chain(detect_alkaline_shock(window, &ph_cfg))
        .chain(detect_salinity_stress(window, &SalinityConfig::default()))
        .collect();
    anomalies.sort_by_key(|a| a.ts);
    anomalies
}

// ---------- skor risiko ----------

/// Kadar air jenuh gambut terendah (Sajarwan dkk., 2021).
const WET_START_PCT: f32 = 79.9;
/// Kadar air jenuh gambut tertinggi (Sajarwan dkk., 2021).
const WET_FULL_PCT: f32 = 87.9;
/// Ambang risiko kebakaran rendah (Kartiwa dkk., 2026).
const DRY_START_PCT: f32 = 37.4;
/// Ambang risiko kebakaran tinggi (Kartiwa dkk., 2026).
const DRY_FULL_PCT: f32 = 32.2;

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
    /// Ambang risiko bawaan untuk lahan gambut tropis.
    ///
    /// - pH 3.0-5.0: Manalu dkk. (2024), E3S Web of Conferences 519 (pH gambut 3-5).
    /// - EC 1.0 mS/cm: Behera dkk. (2021), Frontiers in Plant Science (sayuran peka, 1-2.5 dS/m).
    /// - Skor EC penuh di 4.0 mS/cm (1.0 + 3.0): El-Ramady dkk. (2024), tanah salin ECe > 4 dS/m.
    /// - `ph_scale` 1.0 ketetapan tim.
    fn default() -> Self {
        Self {
            ph_ideal_min: 3.0,
            ph_ideal_max: 5.0,
            ph_scale: 1.0,
            ec_ideal_max: 1.0,
            ec_scale: 3.0,
        }
    }
}

/// Memetakan skor risiko ternormalisasi `[0.0, 1.0]` ke 4 tingkat keparahan.
///
/// Batas 0.30 / 0.60 / 0.85 ketetapan tim. Krisper (2021) mengingatkan bahwa
/// pengelompokan skor menghilangkan detail, karena itu `score` tetap disimpan.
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
/// Rumus skor kelembapan (% volume), dipotong ke 0..1 oleh `make_score`:
/// - `dry`: 0.0 pada 37.4% dan 1.0 pada 32.2%. Kartiwa dkk. (2026), Fire 9(1):24:
///   ambang risiko kebakaran gambut rendah 0.374 dan tinggi 0.322 m3/m3.
/// - `wet`: 0.0 pada 79.9% dan 1.0 pada 87.9%, yaitu rentang kadar air jenuh gambut
///   Sebangau (Sajarwan dkk., 2021, J. Trop. Soils 26(1), Tabel 2).
///
/// Pemakaian angka tersebut sebagai batas skor adalah tafsiran tim dan perlu dikalibrasi.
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
    let wet = (inputs.mean_moisture - WET_START_PCT) / (WET_FULL_PCT - WET_START_PCT);
    let dry = (DRY_START_PCT - inputs.mean_moisture) / (DRY_START_PCT - DRY_FULL_PCT);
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
