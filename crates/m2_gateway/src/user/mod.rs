//! Modul manajemen pengguna, registrasi mandiri, autentikasi, peran (role), dan kepemilikan perangkat.

pub mod kepemilikan;
pub mod model;

pub use kepemilikan::Kepemilikan;
pub use model::{
    buat_id_user_murni, hapus_user_murni, register_mandiri_murni, reset_password_murni,
    sinkron_perangkat_user_murni, tambah_user_dengan_email_murni, tambah_user_murni,
    ubah_role_murni, validasi_password_kuat_murni, verifikasi_login, User,
};
