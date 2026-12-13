//! Fungsi murni peredam noise sinyal sensor (Median dan Trimmed Mean).
//!
//! Seluruh fungsi pada modul ini bersifat *pure* dan imutabel (tanpa `mut`)
//! menggunakan *merge sort* rekursif sehingga irisan input tidak pernah dimutasi.

/// Metode penyaringan noise pada jendela pembacaan sensor Modul 1.
///
/// Hanya mencakup peredam *impulse noise* berbasis statistik urutan (*order statistics*)
/// untuk tahap akuisisi; penghalusan tren seperti EMA berada pada ranah analitik Modul 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMethod {
    /// Tanpa peredaman; mengambil sampel finite terbaru pada jendela.
    None,
    /// Nilai tengah (*running median*); efektif meredam lonjakan (*spike*) sesaat
    /// dengan *breakdown point* 50% (Tukey, 1977).
    Median,
    /// Rata-rata terpotong (*trimmed mean*) setelah membuang `trim` nilai terendah
    /// dan `trim` nilai tertinggi (Tukey & McLaughlin, 1963).
    TrimmedMean {
        /// Jumlah sampel ekstrem yang dibuang dari masing-masing ujung terurut.
        trim: usize,
    },
}

/// Menggabungkan dua irisan `f32` yang sudah terurut naik menjadi satu vektor terurut
/// secara murni tanpa mutasi (*functional merge*).
fn merge_sorted(left: &[f32], right: &[f32]) -> Vec<f32> {
    match (left.split_first(), right.split_first()) {
        (None, _) => right.to_vec(),
        (_, None) => left.to_vec(),
        (Some((&l_head, l_tail)), Some((&r_head, r_tail))) => {
            if l_head.total_cmp(&r_head).is_le() {
                core::iter::once(l_head)
                    .chain(merge_sorted(l_tail, right))
                    .collect()
            } else {
                core::iter::once(r_head)
                    .chain(merge_sorted(left, r_tail))
                    .collect()
            }
        }
    }
}

/// Mengurutkan irisan `f32` secara menaik menggunakan *merge sort* rekursif imutabel.
///
/// Menggunakan `f32::total_cmp` untuk urutan total yang deterministik pada bilangan
/// titik-ambang. Kompleksitas waktu `O(n log n)` sangat ringan untuk ukuran jendela
/// sensor kecil (default 10 sampel).
///
/// Referensi: Knuth, D. E. (1998), *The Art of Computer Programming, Vol. 3:
/// Sorting and Searching*.
fn merge_sort(values: &[f32]) -> Vec<f32> {
    if values.len() <= 1 {
        return values.to_vec();
    }
    let mid = values.len() / 2;
    let (left, right) = values.split_at(mid);
    merge_sorted(&merge_sort(left), &merge_sort(right))
}

/// Menyaring nilai finite (`!NaN` dan `!inf`) lalu mengurutkannya naik secara imutabel.
fn sorted_finite(samples: &[f32]) -> Vec<f32> {
    let finite: Vec<f32> = samples.iter().copied().filter(|v| v.is_finite()).collect();
    merge_sort(&finite)
}

/// Menghitung nilai tengah (*median*) dari irisan sampel finite secara murni.
///
/// Dideklarasikan `pub` agar dapat dipakai ulang oleh submodul kalibrasi otomatis
/// (`calibration::auto_recalibrate_baseline`) dan pipeline penyaringan.
///
/// Rumus pada sampel terurut `x_(1) <= ... <= x_(n)`:
/// - Jika `n` ganjil: `x_((n + 1) / 2)`.
/// - Jika `n` genap: `0.5 * (x_(n / 2) + x_(n / 2 + 1))`.
///
/// Referensi: Tukey, J. W. (1971, 1977), *Exploratory Data Analysis*, Addison-Wesley
/// (penggunaan *running median* untuk menolak *impulse noise* tanpa menggeser level sinyal).
pub fn median(samples: &[f32]) -> Option<f32> {
    let sorted = sorted_finite(samples);
    if sorted.is_empty() {
        return None;
    }
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        Some(sorted[mid])
    } else {
        Some((sorted[mid - 1] + sorted[mid]) * 0.5)
    }
}

/// Menghitung *trimmed mean* secara murni dengan membuang `trim` nilai ekstrem di kedua ujung.
///
/// Rumus pada sampel terurut `x_(1) <= ... <= x_(n)` dengan jumlah pemangkasan aman
/// `k = min(trim, floor((n - 1) / 2))`:
/// `trimmed_mean = (1 / (n - 2k)) * sum_{i = k+1}^{n-k} x_(i)`.
///
/// Batas atas `floor((n - 1) / 2)` menjamin minimal tersisa satu elemen tengah sehingga
/// tidak terjadi pembagian dengan nol.
///
/// Referensi:
/// - Tukey, J. W., & McLaughlin, D. H. (1963), *Less Vulnerable Confidence and
///   Significance Procedures for Location Based on a Single Sample: Trimming/Winsorization 1*.
/// - Wilcox, R. R. (2012), *Introduction to Robust Estimation and Hypothesis Testing*.
pub fn trimmed_mean(samples: &[f32], trim: usize) -> Option<f32> {
    let sorted = sorted_finite(samples);
    if sorted.is_empty() {
        return None;
    }
    let k = trim.min(sorted.len().saturating_sub(1) / 2);
    let kept = &sorted[k..sorted.len() - k];
    let sum: f32 = kept.iter().copied().sum();
    Some(sum / kept.len() as f32)
}

/// Menerapkan metode filter terpilih pada urutan sampel kronologis secara murni.
///
/// Mengembalikan `None` apabila seluruh elemen pada `samples` tidak finite atau kosong.
pub fn apply_filter(samples: &[f32], method: FilterMethod) -> Option<f32> {
    match method {
        FilterMethod::None => samples.iter().copied().rev().find(|v| v.is_finite()),
        FilterMethod::Median => median(samples),
        FilterMethod::TrimmedMean { trim } => trimmed_mean(samples, trim),
    }
}
