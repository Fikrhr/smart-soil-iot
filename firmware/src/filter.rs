//! Fungsi peredaman *impulse noise* berbasis statistik urutan untuk lingkungan `#![no_std]`.
//!
//! Seluruh fungsi publik bersifat *externally pure* (`samples: &[u16] -> Option<u16>`):
//! irisan input tidak pernah dimutasi. Pengurutan dikonsentrasikan pada satu helper internal
//! `sorted_copy` memakai salinan *stack* berukuran tetap `[u16; N]` karena `#![no_std]`
//! pada ESP32 tidak menggunakan alokasi *heap*.

/// Menyalin irisan sampel `u16` ke larik *stack* berukuran tetap `N` lalu mengurutkannya naik.
///
/// Mengisolasi satu-satunya mutasi lokal *stack* (`sort_unstable`) agar `median_u16` dan
/// `trimmed_mean_u16` tetap bebas duplikasi dan bebas `mut`.
fn sorted_copy<const N: usize>(samples: &[u16]) -> Option<([u16; N], usize)> {
    let len = samples.len();
    if len == 0 || len > N {
        return None;
    }

    let mut buf = [0u16; N];
    buf[..len].copy_from_slice(samples);
    buf[..len].sort_unstable();
    Some((buf, len))
}

/// Menghitung nilai tengah (*median*) secara murni dari sampel ADC `u16`.
///
/// Rumus pada sampel terurut `x_(1) <= ... <= x_(n)`:
/// - `n` ganjil: `x_((n + 1) / 2)`.
/// - `n` genap: `floor((x_(n / 2) + x_(n / 2 + 1)) / 2)` (menggunakan `u32` agar bebas *overflow*).
///
/// Referensi: Tukey, J. W. (1971, 1977), *Exploratory Data Analysis*, Addison-Wesley.
pub fn median_u16<const N: usize>(samples: &[u16]) -> Option<u16> {
    let (sorted, len) = sorted_copy::<N>(samples)?;
    let mid = len / 2;
    if len % 2 == 1 {
        Some(sorted[mid])
    } else {
        Some(((sorted[mid - 1] as u32 + sorted[mid] as u32) / 2) as u16)
    }
}

/// Menghitung *trimmed mean* dengan membuang `trim` sampel terendah dan `trim` sampel tertinggi.
///
/// Rumus pada sampel terurut dengan `k = min(trim, floor((n - 1) / 2))`:
/// `trimmed_mean = floor((1 / (n - 2k)) * sum_{i = k+1}^{n-k} x_(i))`.
///
/// Referensi:
/// - Tukey, J. W., & McLaughlin, D. H. (1963), *Trimming/Winsorization 1*.
/// - Wilcox, R. R. (2012), *Introduction to Robust Estimation and Hypothesis Testing*.
pub fn trimmed_mean_u16<const N: usize>(samples: &[u16], trim: usize) -> Option<u16> {
    let (sorted, len) = sorted_copy::<N>(samples)?;
    let k = trim.min(len.saturating_sub(1) / 2);
    let kept = &sorted[k..len - k];
    let sum: u32 = kept.iter().map(|&v| v as u32).sum();
    Some((sum / kept.len() as u32) as u16)
}
