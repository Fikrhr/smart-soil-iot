// ============================================================================
// FILE: src/user/model.rs
// STATUS: 100% PURE FUNCTIONS & IMMUTABLE DATA STRUCTURES (Tanpa `mut`, Early Return)
// FITUR : Registrasi Mandiri (RBAC Aman), Login Verification, & Manajemen Peran
// ============================================================================

use super::Kepemilikan;
use crate::rbac::Role;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Struktur Pengguna Sistem Smart Soil IoT.
/// Field `password` memakai `skip_serializing` agar tidak pernah bocor ke JSON response API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    #[serde(default)]
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub email: String,
    pub role: Role,
    pub perangkat: Vec<String>,
    #[serde(default, skip_serializing)]
    pub password: Option<String>,
}

/// Fungsi murni deterministik: Membentuk ID unik pengguna (`usr-<slug>`) tanpa mutasi.
pub fn buat_id_user_murni(username: &str) -> String {
    let slug: String = username
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("usr-{slug}")
}

/// Fungsi murni: Validasi format dasar alamat email.
fn validasi_email_murni(email: &str) -> Result<String, String> {
    let clean = email.trim().to_lowercase();
    let Some((lokal, domain)) = clean.split_once('@') else {
        return Err("Format email tidak valid (harus memuat '@')".to_string());
    };
    if lokal.is_empty() || !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.')
    {
        return Err("Format domain email tidak valid".to_string());
    }
    Ok(clean)
}

/// Fungsi murni: Menentukan role yang diizinkan saat pendaftaran mandiri (Self-Register).
/// Menolak keras percobaan mendaftar sebagai `Admin` dari halaman publik.
fn tentukan_role_register_mandiri(requested_role: Option<&str>) -> Result<Role, String> {
    let Some(raw) = requested_role.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Role::Operator);
    };
    let Some(parsed) = Role::from_str_role(raw) else {
        return Err(format!(
            "Peran '{raw}' tidak dikenali (pilih Operator/Petani atau Viewer/Peneliti)"
        ));
    };
    if parsed == Role::Admin {
        return Err(
            "Akses ditolak: Pendaftaran mandiri tidak diizinkan memilih peran Admin".to_string(),
        );
    }
    Ok(parsed)
}

impl User {
    /// Fungsi murni: Membuat pengguna baru lengkap dengan ID deterministik dan email default.
    pub fn new(username: &str, role: Role) -> Self {
        let clean = username.trim();
        let slug = clean.to_lowercase();
        Self {
            id: buat_id_user_murni(clean),
            username: clean.to_string(),
            email: format!("{slug}@smartsoil.id"),
            role,
            perangkat: Vec::new(),
            password: None,
        }
    }

    /// Fungsi murni & Immutable: Menetapkan alamat email pengguna.
    pub fn with_email(self, email: &str) -> Self {
        Self {
            email: email.trim().to_lowercase(),
            ..self
        }
    }

    /// Fungsi murni & Immutable: Menetapkan password untuk autentikasi backend.
    pub fn with_password(self, password: &str) -> Self {
        Self {
            password: Some(password.to_string()),
            ..self
        }
    }

    /// Fungsi murni & Immutable: Menghasilkan `User` baru dengan peran (`Role`) yang diperbarui.
    pub fn with_role(&self, role_baru: Role) -> Self {
        Self {
            role: role_baru,
            ..self.clone()
        }
    }

    /// Fungsi murni & Immutable: Menambahkan perangkat ke daftar milik user menggunakan `.chain()`.
    pub fn tambah_perangkat_murni(&self, device_id: &str) -> Self {
        if self.memiliki(device_id) {
            return self.clone();
        }
        let perangkat_baru = self
            .perangkat
            .iter()
            .cloned()
            .chain(std::iter::once(device_id.to_string()))
            .collect();
        Self {
            perangkat: perangkat_baru,
            ..self.clone()
        }
    }

    /// Fungsi murni: Mengecek apakah user memiliki perangkat tertentu.
    pub fn memiliki(&self, device_id: &str) -> bool {
        self.perangkat.iter().any(|id| id == device_id)
    }
}

/// Autentikasi (*Authentication*): Memverifikasi username & password secara fungsional murni.
pub fn verifikasi_login<'a>(
    users: &'a [User],
    username: &str,
    password: &str,
) -> Result<&'a User, String> {
    let clean_user = username.trim();
    let user = users
        .iter()
        .find(|u| u.username == clean_user)
        .ok_or_else(|| "Username atau password salah".to_string())?;

    match user.password.as_deref() {
        Some(saved) if saved == password => Ok(user),
        _ => Err("Username atau password salah".to_string()),
    }
}

/// Registrasi Mandiri (*Self-Registration*):
/// Mengizinkan petani (`Operator`) atau peneliti (`Viewer`) membuat akun sendiri dengan aman:
/// - Dilarang memilih role `Admin`.
/// - Akun baru memiliki `0` perangkat hingga dipetakan oleh `Admin` (isolasi RBAC terjaga).
pub fn register_mandiri_murni(
    users: &[User],
    username: &str,
    email: &str,
    password: &str,
    requested_role: Option<&str>,
) -> Result<Vec<User>, String> {
    let clean_name = username.trim();
    if clean_name.is_empty() {
        return Err("Username tidak boleh kosong".to_string());
    }
    let clean_email = validasi_email_murni(email)?;
    if password.trim().len() < 4 {
        return Err("Password minimal 4 karakter".to_string());
    }
    let role = tentukan_role_register_mandiri(requested_role)?;

    if users
        .iter()
        .any(|u| u.username.eq_ignore_ascii_case(clean_name))
    {
        return Err(format!("Username '{clean_name}' sudah terdaftar"));
    }
    if users
        .iter()
        .any(|u| !u.email.is_empty() && u.email.eq_ignore_ascii_case(&clean_email))
    {
        return Err(format!("Email '{clean_email}' sudah terdaftar"));
    }

    let user_baru = User::new(clean_name, role)
        .with_email(&clean_email)
        .with_password(password.trim());

    Ok(users
        .iter()
        .cloned()
        .chain(std::iter::once(user_baru))
        .collect())
}

/// Manajemen User oleh Admin: Menambahkan pengguna baru dengan email opsional secara immutable.
pub fn tambah_user_dengan_email_murni(
    users: &[User],
    username: &str,
    email: Option<&str>,
    password: &str,
    role: Role,
) -> Result<Vec<User>, String> {
    let clean_name = username.trim();
    if clean_name.is_empty() {
        return Err("Username tidak boleh kosong".to_string());
    }
    if password.trim().len() < 4 {
        return Err("Password minimal 4 karakter".to_string());
    }
    if users
        .iter()
        .any(|u| u.username.eq_ignore_ascii_case(clean_name))
    {
        return Err(format!("Username '{clean_name}' sudah terdaftar"));
    }

    let resolved_email = match email.map(str::trim).filter(|e| !e.is_empty()) {
        Some(raw_email) => validasi_email_murni(raw_email)?,
        None => format!("{}@smartsoil.id", clean_name.to_lowercase()),
    };

    if users
        .iter()
        .any(|u| !u.email.is_empty() && u.email.eq_ignore_ascii_case(&resolved_email))
    {
        return Err(format!("Email '{resolved_email}' sudah terdaftar"));
    }

    let user_baru = User::new(clean_name, role)
        .with_email(&resolved_email)
        .with_password(password.trim());

    Ok(users
        .iter()
        .cloned()
        .chain(std::iter::once(user_baru))
        .collect())
}

/// Manajemen User oleh Admin (kompatibel): Menambahkan user baru secara immutable menggunakan `.chain()`.
pub fn tambah_user_murni(
    users: &[User],
    username: &str,
    password: &str,
    role: Role,
) -> Result<Vec<User>, String> {
    tambah_user_dengan_email_murni(users, username, None, password, role)
}

/// Mengubah role user secara immutable menggunakan `.map()`, serta mencegah
/// penghapusan Admin terakhir agar sistem tidak terkunci.
pub fn ubah_role_murni(
    users: &[User],
    target_username: &str,
    role_baru: Role,
) -> Result<Vec<User>, String> {
    let target = users
        .iter()
        .find(|u| u.username == target_username)
        .ok_or_else(|| format!("Pengguna '{target_username}' tidak ditemukan"))?;

    let jumlah_admin = users.iter().filter(|u| u.role == Role::Admin).count();
    if target.role == Role::Admin && role_baru != Role::Admin && jumlah_admin <= 1 {
        return Err("Tidak dapat mengubah peran satu-satunya Admin utama".to_string());
    }

    let next_users = users
        .iter()
        .map(|u| {
            if u.username == target_username {
                u.with_role(role_baru.clone())
            } else {
                u.clone()
            }
        })
        .collect();

    Ok(next_users)
}

/// Menghapus pengguna secara immutable menggunakan `.filter()`.
pub fn hapus_user_murni(users: &[User], target_username: &str) -> Result<Vec<User>, String> {
    let target = users
        .iter()
        .find(|u| u.username == target_username)
        .ok_or_else(|| format!("Pengguna '{target_username}' tidak ditemukan"))?;

    let jumlah_admin = users.iter().filter(|u| u.role == Role::Admin).count();
    if target.role == Role::Admin && jumlah_admin <= 1 {
        return Err("Tidak dapat menghapus satu-satunya Admin utama".to_string());
    }

    Ok(users
        .iter()
        .filter(|u| u.username != target_username)
        .cloned()
        .collect())
}

/// Fungsi murni (HOF tanpa `mut`): Menyinkronkan daftar `perangkat` terurut pada setiap `User`
/// menggunakan `BTreeSet` berdasarkan pemetaan `Kepemilikan`.
pub fn sinkron_perangkat_user_murni(users: &[User], kepemilikan: &Kepemilikan) -> Vec<User> {
    users
        .iter()
        .map(|u| {
            let milik_terurut: Vec<String> = kepemilikan
                .perangkat_milik(&u.username)
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            User {
                perangkat: milik_terurut,
                ..u.clone()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_authentication_and_role_management_pure() {
        let u_admin = User::new("admin_utama", Role::Admin)
            .with_email("admin@smartsoil.id")
            .with_password("admin123");
        let users0 = vec![u_admin];

        // 1. Admin utama tidak boleh diturunkan role-nya jika satu-satunya Admin
        assert!(ubah_role_murni(&users0, "admin_utama", Role::Viewer).is_err());

        // 2. Self-Register sebagai Petani (Operator) berhasil & punya 0 perangkat
        let users1 = register_mandiri_murni(
            &users0,
            "petani_baru",
            "petani.baru@desa.id",
            "rahasia123",
            Some("Operator"),
        )
        .unwrap();
        assert_eq!(users1.len(), 2);
        let registered = verifikasi_login(&users1, "petani_baru", "rahasia123").unwrap();
        assert_eq!(registered.id, "usr-petani-baru");
        assert_eq!(registered.role, Role::Operator);
        assert!(registered.perangkat.is_empty());

        // 3. Self-Register mencoba pilih Admin wajib ditolak!
        let hack_admin = register_mandiri_murni(
            &users1,
            "penyusup",
            "hacker@jahat.com",
            "hack1234",
            Some("Admin"),
        );
        assert!(hack_admin.is_err());

        // 4. Duplikat email atau username wajib ditolak
        assert!(register_mandiri_murni(
            &users1,
            "petani_lain",
            "petani.baru@desa.id",
            "1234",
            None
        )
        .is_err());

        // 5. Ubah role & hapus user bekerja secara imutabel
        let users2 = ubah_role_murni(&users1, "petani_baru", Role::Viewer).unwrap();
        assert_eq!(users1[1].role, Role::Operator);
        assert_eq!(users2[1].role, Role::Viewer);

        let users3 = hapus_user_murni(&users2, "petani_baru").unwrap();
        assert_eq!(users3.len(), 1);
    }
}
