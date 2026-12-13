//! Kalkulasi statistik, SQI, tren, prakiraan, dan anomali tanah.

pub mod anomaly;
pub mod forecast;
pub mod sqi;
pub mod statistics;
pub mod trends;

use chrono::{DateTime, Utc};
use soil_contracts::{Confidence, Parameter, QualityFlag, ReadingWindow};

/// Satu langkah penggabungan murni dua irisan terurut untuk *stable merge sort*.
///
/// Membandingkan elemen terdepan (`split_first`) dari `left` dan `right`, memilih elemen
/// dengan kunci lebih kecil (`<=` agar urutan asli elemen berkunci sama tetap terjaga),
/// lalu mengembalikan tuple `(elemen_terpilih, sisa_kiri, sisa_kanan)`.
fn step_merge<'a, T, K, F>(left: &'a [T], right: &'a [T], key: &F) -> Option<(T, &'a [T], &'a [T])>
where
    T: Clone,
    K: Ord,
    F: Fn(&T) -> K,
{
    match (left.split_first(), right.split_first()) {
        (Some((lh, lt)), Some((rh, rt))) => {
            if key(lh) <= key(rh) {
                Some((lh.clone(), lt, right))
            } else {
                Some((rh.clone(), left, rt))
            }
        }
        (Some((lh, lt)), None) => Some((lh.clone(), lt, right)),
        (None, Some((rh, rt))) => Some((rh.clone(), left, rt)),
        (None, None) => None,
    }
}

/// Menggabungkan dua irisan terurut menjadi satu `Vec` terurut stabil dalam waktu O(n)
/// menggunakan *unfold* murni `std::iter::successors` tanpa variabel `mut`.
fn merge_sorted_by_key<T, K, F>(left: &[T], right: &[T], key: &F) -> Vec<T>
where
    T: Clone,
    K: Ord,
    F: Fn(&T) -> K,
{
    std::iter::successors(step_merge(left, right, key), |(_, l, r)| {
        step_merge(l, r, key)
    })
    .map(|(item, _, _)| item)
    .collect()
}

/// Mengurutkan irisan secara stabil (O(n log n)) dengan *merge sort* rekursif murni tanpa `mut`.
///
/// Memecah input menjadi dua bagian (`split_at`), mengurutkan masing-masing secara rekursif
/// (kedalaman tumpukan O(log n)), lalu menggabungkannya dengan `merge_sorted_by_key`.
pub(crate) fn sort_by_key_pure<T, K, F>(items: &[T], key: &F) -> Vec<T>
where
    T: Clone,
    K: Ord,
    F: Fn(&T) -> K,
{
    if items.len() <= 1 {
        return items.to_vec();
    }
    let (left, right) = items.split_at(items.len() / 2);
    let sorted_left = sort_by_key_pure(left, key);
    let sorted_right = sort_by_key_pure(right, key);
    merge_sorted_by_key(&sorted_left, &sorted_right, key)
}

/// Mengambil deret satu parameter dari `ReadingWindow` yang bernilai finite dan terurut
/// kronologis secara fungsional murni (tanpa `mut` dan tanpa mengubah urutan sampel bertimestamp sama).
pub(crate) fn ordered_finite_series(
    window: &ReadingWindow,
    param: Parameter,
) -> Vec<(DateTime<Utc>, f32)> {
    let finite: Vec<(DateTime<Utc>, f32)> = window
        .series(param)
        .into_iter()
        .filter(|(_, v)| v.is_finite())
        .collect();
    sort_by_key_pure(&finite, &|&(ts, _)| ts)
}

/// Menghitung tingkat kepercayaan (`0.0..=1.0`) berdasarkan jumlah dan kualitas sampel.
///
/// Dasar penetapan parameter:
/// - Penyebut `30.0`: mengacu kaidah praktis *Central Limit Theorem* (`n >= 30`; Devore, 2016,
///   *Probability and Statistics for Engineering and the Sciences*) sebagai ukuran sampel
///   minimum agar estimasi rata-rata jendela stabil secara statistik (`confidence = 1.0`).
/// - `QualityFlag::Good` berbobot `1.0` (penuh).
/// - `QualityFlag::Suspect` berbobot `0.5` (penalti setengah bobot agar ketidakpastian sensor
///   tercermin pada `Confidence` tanpa membuang seluruh informasi tren).
/// - Pembacaan non-usable (`Bad` / `Calibrating`) atau non-finite diabaikan (`0.0`).
pub(crate) fn quality_weighted_confidence(window: &ReadingWindow) -> Confidence {
    let effective_samples: f32 = window
        .readings
        .iter()
        .filter(|r| r.is_usable() && r.moisture_pct.is_finite())
        .map(|r| match r.quality {
            QualityFlag::Good => 1.0,
            QualityFlag::Suspect => 0.5,
            _ => 0.0,
        })
        .sum();
    Confidence::new(effective_samples / 30.0)
}
