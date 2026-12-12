// ============================================================================
// FILE: src/rbac/validasi.rs
// STATUS: 100% PURE FUNCTIONS (Tanpa `mut`, Tanpa Loop Imperatif, Early Return)
// ARSITEKTUR KEAMANAN MODUL 2:
//   1. Authentication Parser (`parse_bearer_token`, `parse_basic_auth`)
//   2. Role Permission Matrix (`validasi_akses`)
//   3. Authorization & Ownership Isolation (`authorize_action` / `otorisasi_aksi_perangkat`)
// ============================================================================

use super::role::Role;
use crate::user::Kepemilikan;
use serde::{Deserialize, Serialize};

/// Aksi yang dikendalikan oleh Role-Based Access Control (RBAC):
/// - `Baca`: Melihat data sensor (`Admin`, `Viewer`, dan `Operator` pemilik perangkat)
/// - `Kontrol`: Mengubah interval sampling perangkat (`Admin`, `Operator` pemilik sah)
/// - `Hapus`: Menghapus perangkat dari sistem (Khusus `Admin`)
/// - `Registrasi`: Provisioning perangkat baru & pemetaan pemilik (Khusus `Admin`)
/// - `KelolaUser`: Menambah user oleh Admin, ubah role, atau hapus user (Khusus `Admin`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aksi {
    Baca,
    Kontrol,
    Hapus,
    Registrasi,
    KelolaUser,
}

impl Aksi {
    /// Fungsi murni: Mengubah string aksi menjadi enum `Aksi` (case-insensitive).
    pub fn from_str_aksi(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "baca" | "read" => Some(Self::Baca),
            "kontrol" | "control" => Some(Self::Kontrol),
            "hapus" | "delete" => Some(Self::Hapus),
            "registrasi" | "register" => Some(Self::Registrasi),
            "kelola_user" | "manage_user" => Some(Self::KelolaUser),
            _ => None,
        }
    }
}

/// Matriks Izin RBAC Murni: Memeriksa apakah `Role` diizinkan melakukan `Aksi`.
pub fn validasi_akses(role: &Role, aksi: &Aksi) -> bool {
    matches!(
        (role, aksi),
        (Role::Admin, _)
            | (Role::Operator, Aksi::Baca | Aksi::Kontrol)
            | (Role::Viewer, Aksi::Baca)
    )
}

/// Filter visibilitas perangkat (Data Isolation):
/// `Operator` (Petani) hanya boleh melihat perangkat yang terdaftar atas namanya sendiri.
pub fn boleh_lihat_perangkat(role: &Role, username: &str, pemilik_perangkat: Option<&str>) -> bool {
    match role {
        Role::Admin | Role::Viewer => true,
        Role::Operator => pemilik_perangkat == Some(username),
    }
}

/// Filter visibilitas pembacaan data sensor (Data Isolation):
/// `Operator` (Petani) hanya boleh membaca data dari lahan miliknya sendiri.
pub fn boleh_lihat_reading(role: &Role, username: &str, owner_reading: &str) -> bool {
    match role {
        Role::Admin | Role::Viewer => true,
        Role::Operator => owner_reading == username,
    }
}

/// Verifikasi header API Key gateway (`X-API-Key`).
pub fn verify_api_key(provided: Option<&str>, expected: &str) -> Result<(), String> {
    match provided {
        Some(key) if key == expected => Ok(()),
        Some(_) => Err("API Key tidak valid (Unauthorized)".to_string()),
        None => Err("Header X-API-Key tidak ditemukan".to_string()),
    }
}

/// Authentication Parser: Mengekstrak token sesi dari `Authorization: Bearer <token>`.
pub fn parse_bearer_token(auth_header: &str) -> Option<&str> {
    let trimmed = auth_header.trim();
    trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// Authentication Parser: Mengekstrak `(username, password)` dari `Authorization: Basic <base64>`.
pub fn parse_basic_auth(auth_header: &str) -> Option<(String, String)> {
    let trimmed = auth_header.trim();
    let encoded = trimmed
        .strip_prefix("Basic ")
        .or_else(|| trimmed.strip_prefix("basic "))?
        .trim();

    let decoded_bytes = decode_base64_murni(encoded)?;
    let decoded_str = String::from_utf8(decoded_bytes).ok()?;
    let (user, pass) = decoded_str.split_once(':')?;
    Some((user.to_string(), pass.to_string()))
}

/// Fungsi murni (100% tanpa `mut` & tanpa loop `for`):
/// Mendekode string Base64 menggunakan iterator `.chunks(4).flat_map(...)`.
fn decode_base64_murni(input: &str) -> Option<Vec<u8>> {
    let sextets: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .map(|b| match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        })
        .collect::<Option<Vec<u8>>>()?;

    if sextets.chunks(4).any(|chunk| chunk.len() == 1) {
        return None;
    }

    let decoded = sextets
        .chunks(4)
        .flat_map(|chunk| match chunk {
            [a, b, c, d] => vec![(a << 2) | (b >> 4), (b << 4) | (c >> 2), (c << 6) | d],
            [a, b, c] => vec![(a << 2) | (b >> 4), (b << 4) | (c >> 2)],
            [a, b] => vec![(a << 2) | (b >> 4)],
            _ => Vec::new(),
        })
        .collect();

    Some(decoded)
}

/// Authorization Guard (Flat Early-Return — Bebas *Tower of Doom*):
/// Memvalidasi hak akses berdasarkan `Role` sekaligus `Kepemilikan` perangkat.
pub fn authorize_action(
    username: &str,
    role: &Role,
    aksi: &Aksi,
    device_id: &str,
    kepemilikan: &Kepemilikan,
) -> Result<String, String> {
    if !validasi_akses(role, aksi) {
        return Err(format!(
            "Akses ditolak (RBAC): Role {role:?} tidak diizinkan melakukan aksi {aksi:?}"
        ));
    }

    if *role != Role::Operator {
        return Ok(format!(
            "Diizinkan: '{username}' ({role:?}) berhak melakukan {aksi:?} pada '{device_id}'"
        ));
    }

    let Some(owner) = kepemilikan.pemilik(device_id) else {
        return Err(format!(
            "Perangkat '{device_id}' belum memiliki pemetaan pemilik"
        ));
    };

    if owner != username {
        return Err(format!(
            "Akses ditolak (Ownership): Perangkat '{device_id}' adalah milik '{owner}', bukan '{username}'"
        ));
    }

    Ok(format!(
        "Diizinkan: Operator '{username}' adalah pemilik sah perangkat '{device_id}'"
    ))
}

/// Nama fungsi kompatibel untuk pengecekan otorisasi aksi perangkat.
pub fn otorisasi_aksi_perangkat(
    username: &str,
    role: &Role,
    aksi: &Aksi,
    device_id: &str,
    kepemilikan: &Kepemilikan,
) -> Result<String, String> {
    authorize_action(username, role, aksi, device_id, kepemilikan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::PlotMeta;

    #[test]
    fn test_rbac_matrix() {
        assert!(validasi_akses(&Role::Admin, &Aksi::Hapus));
        assert!(validasi_akses(&Role::Admin, &Aksi::Registrasi));
        assert!(validasi_akses(&Role::Admin, &Aksi::KelolaUser));
        assert!(validasi_akses(&Role::Operator, &Aksi::Kontrol));
        assert!(!validasi_akses(&Role::Operator, &Aksi::Hapus));
        assert!(!validasi_akses(&Role::Operator, &Aksi::Registrasi));
        assert!(validasi_akses(&Role::Viewer, &Aksi::Baca));
        assert!(!validasi_akses(&Role::Viewer, &Aksi::Kontrol));
    }

    #[test]
    fn test_basic_auth_and_visibility_pure() {
        let parsed = parse_basic_auth("Basic cGV0YW5pX2J1ZGk6YnVkaTEyMw==").unwrap();
        assert_eq!(parsed, ("petani_budi".to_string(), "budi123".to_string()));

        assert!(boleh_lihat_perangkat(
            &Role::Operator,
            "petani_budi",
            Some("petani_budi")
        ));
        assert!(!boleh_lihat_perangkat(
            &Role::Operator,
            "petani_budi",
            Some("petani_siti")
        ));
        assert!(boleh_lihat_perangkat(
            &Role::Viewer,
            "peneliti_rina",
            Some("petani_budi")
        ));
    }

    #[test]
    fn test_device_ownership_authorization() {
        let plot = PlotMeta {
            plot_id: "PLOT-01".to_string(),
            name: "Petak Nanas Gambut".to_string(),
            latitude: -2.21,
            longitude: 113.92,
            area_ha: 1.5,
            plant: "nanas".to_string(),
        };
        let kepemilikan =
            Kepemilikan::new().tetapkan_lengkap_murni("esp32-gambut-01", "petani_budi", plot);

        assert!(authorize_action(
            "petani_budi",
            &Role::Operator,
            &Aksi::Kontrol,
            "esp32-gambut-01",
            &kepemilikan
        )
        .is_ok());

        assert!(authorize_action(
            "petani_siti",
            &Role::Operator,
            &Aksi::Kontrol,
            "esp32-gambut-01",
            &kepemilikan
        )
        .is_err());

        assert!(authorize_action(
            "petani_siti",
            &Role::Operator,
            &Aksi::Baca,
            "esp32-gambut-01",
            &kepemilikan
        )
        .is_err());

        assert!(authorize_action(
            "admin_utama",
            &Role::Admin,
            &Aksi::Hapus,
            "esp32-gambut-01",
            &kepemilikan
        )
        .is_ok());
    }
}
