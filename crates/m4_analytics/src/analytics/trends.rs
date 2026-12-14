//! Regresi tren deret waktu multi-parameter untuk analitik tanah.

use chrono::{DateTime, Utc};
use soil_contracts::{Confidence, Parameter, ReadingWindow, Trend, TrendDirection};

/// Menghitung kemiringan regresi linear sederhana (satuan per jam) pada deret `(waktu, nilai)`.
///
/// Mengembalikan `None` jika jumlah titik kurang dari dua, semua timestamp
/// identik, atau ada nilai non-finite. Input tidak diubah atau diurutkan.
fn linear_regression_slope(points: &[(DateTime<Utc>, f64)]) -> Option<f64> {
    if points.len() < 2 || points.iter().any(|(_, value)| !value.is_finite()) {
        return None;
    }

    let start = points[0].0;
    let elapsed_hours: Vec<f64> = points
        .iter()
        .map(|(timestamp, _)| {
            timestamp.signed_duration_since(start).num_milliseconds() as f64 / 3_600_000.0
        })
        .collect();
    let n = points.len() as f64;
    let mean_x = elapsed_hours.iter().fold(0.0, |acc, x| acc + x) / n;
    let mean_y = points.iter().fold(0.0, |acc, (_, value)| acc + value) / n;
    let sum_squared_x = elapsed_hours
        .iter()
        .fold(0.0, |acc, x| acc + (x - mean_x).powi(2));

    if sum_squared_x == 0.0 || !sum_squared_x.is_finite() {
        return None;
    }

    let covariance = elapsed_hours
        .iter()
        .zip(points.iter())
        .fold(0.0, |acc, (x, (_, value))| {
            acc + (x - mean_x) * (value - mean_y)
        });

    let slope = covariance / sum_squared_x;
    slope.is_finite().then_some(slope)
}

/// Menghitung kemiringan regresi linear kelembapan terhadap waktu (*Ordinary Least Squares*).
///
/// Wrapper publik atas `linear_regression_slope` yang mengekspresikan laju pengeringan
/// tanah dalam persentase kelembapan per jam (`%/jam`). Nilai negatif menunjukkan
/// pengeringan, sedangkan nilai positif menunjukkan peningkatan kelembapan. Titik harus
/// diberikan dalam urutan waktu dan tidak diurutkan atau dimutasi oleh fungsi.
///
/// Alur perhitungan OLS (Hyndman & Athanasopoulos, 2021, *Forecasting: Principles and
/// Practice*, 3rd ed.):
/// 1. Konversi setiap timestamp menjadi selisih jam `x_i` terhadap sampel pertama.
/// 2. Hitung rata-rata waktu `mean_x` dan rata-rata nilai `mean_y`.
/// 3. Hitung `slope = Σ((x_i - mean_x)(y_i - mean_y)) / Σ((x_i - mean_x)²)`.
///
/// Mengembalikan `None` jika jumlah titik kurang dari dua, semua timestamp
/// identik (`Σ(x_i - mean_x)² == 0`), atau ada nilai waktu/kelembapan non-finite.
pub fn drying_rate_regression(points: &[(DateTime<Utc>, f64)]) -> Option<f64> {
    linear_regression_slope(points)
}

/// Menghitung kemiringan regresi linear sederhana (satuan per jam) untuk data `f32`.
///
/// Mengembalikan `None` jika jumlah titik kurang dari dua, seluruh timestamp
/// identik, atau terdapat nilai non-finite.
pub fn slope_per_hour(points: &[(DateTime<Utc>, f32)]) -> Option<f32> {
    if points.len() < 2 || points.iter().any(|(_, y)| !y.is_finite()) {
        return None;
    }
    let points_f64: Vec<(DateTime<Utc>, f64)> =
        points.iter().map(|&(ts, y)| (ts, f64::from(y))).collect();
    let slope = linear_regression_slope(&points_f64)? as f32;
    slope.is_finite().then_some(slope)
}

/// Ambang sensitivitas perubahan per jam (*deadband* noise) untuk mengklasifikasikan arah tren
/// pada masing-masing parameter tanah.
///
/// Setiap parameter dipisahkan secara eksplisit karena memiliki satuan dan resolusi fisik berbeda:
/// - `Moisture` (`0.5 %/jam`): skala 0–100% VWC; perubahan < 0.5%/jam setara noise fluktuasi
///   sensor kapasitif/TDR standar (~±1–2% VWC; FAO-56 / spesifikasi sensor tanah IoT).
/// - `Temperature` (`0.5 °C/jam`): perubahan < 0.5 °C/jam berada dalam pita resolusi & drift
///   termal harian sensor suhu tanah (mis. DS18B20 ±0.5 °C).
/// - `Npk` (`0.5 %/jam`): sensor NPK serial 3-kabel Modul 1 memetakan indeks kesuburan
///   komposit (`0..300`) secara linear ke skala `0–100%` (`(base + value) / 3.0`), sehingga
///   resolusi kuantisasi 1 step bulat setara `1/3 ≈ 0.33%`. Deadband `0.5%/jam` (~1.5 step)
///   menyaring jitter ±1 digit kuantisasi sekaligus selaras dengan skala `0–100%` kelembapan.
/// - `Ph` (`0.05 unit pH/jam`): rentang biologis pH sangat sempit (0–14, efektif 3.5–8.0) dan
///   bersifat logaritmik (Khaleel & Anderson, 2025, ISU Pressbooks), sehingga pergeseran
///   0.05/jam (0.6 unit/12 jam) sudah bermakna secara agronomis.
/// - `Ec` (`0.05 mS/cm/jam`): rentang operasional EC umumnya 0–4 mS/cm (FAO-29, Ayers &
///   Westcot, 1985), sehingga perubahan 0.05 mS/cm/jam (0.6 mS/cm dalam 12 jam) cukup
///   signifikan untuk menandai tren akumulasi garam atau pencucian hara.
pub fn trend_threshold(param: Parameter) -> f32 {
    match param {
        Parameter::Moisture => 0.5,
        Parameter::Temperature => 0.5,
        Parameter::Npk => 0.5,
        Parameter::Ph => 0.05,
        Parameter::Ec => 0.05,
    }
}

/// Evaluasi tren per jam untuk parameter tertentu (kelembapan, pH, EC, atau suhu).
///
/// Menghitung kemiringan regresi linear per jam dan mengklasifikasikan arahnya
/// menjadi `Rising`, `Falling`, atau `Stable` berdasarkan ambang sensitivitas
/// parameter yang bersangkutan.
///
/// Penggunaan di sistem:
/// - Dipanggil oleh `pipeline::process_soil_pipeline` untuk setiap parameter terpantau
///   dan disimpan ke `AnalysisResult.trends`.
/// - Hasil klasifikasi `TrendDirection` (`Rising`/`Falling`/`Stable`) dikonsumsi oleh
///   `presentation.rs` untuk ringkasan status lahan serta diselaraskan dengan proyeksi
///   `analytics::forecast`.
pub fn evaluate_trend(
    param: Parameter,
    points: &[(DateTime<Utc>, f32)],
    confidence: Confidence,
) -> Option<Trend> {
    let slope = slope_per_hour(points)?;
    let threshold = trend_threshold(param);
    let direction = if slope > threshold {
        TrendDirection::Rising
    } else if slope < -threshold {
        TrendDirection::Falling
    } else {
        TrendDirection::Stable
    };

    Some(Trend {
        parameter: param,
        direction,
        slope_per_hour: slope,
        confidence,
    })
}

/// Mengevaluasi tren per jam untuk beberapa parameter sekaligus dari satu `ReadingWindow`.
///
/// Parameter dengan data tidak cukup atau tidak valid dilewati tanpa menyebabkan panic.
pub fn evaluate_multi_parameter_trends(
    window: &ReadingWindow,
    parameters: &[Parameter],
    confidence: Confidence,
) -> Vec<Trend> {
    parameters
        .iter()
        .filter_map(|&param| {
            let series = window.series(param);
            evaluate_trend(param, &series, confidence)
        })
        .collect()
}

#[cfg(test)]
#[path = "trends_tests.rs"]
mod tests;
