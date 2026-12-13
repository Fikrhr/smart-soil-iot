//! Endpoint HTTP Autentikasi, RBAC, Kontrol Perangkat, dan Manajemen Pengguna Modul 2.
//!
//! Mendukung penuh UI Dashboard Terpadu (`/api/auth/*`, `/api/state`, `/api/devices/*`, `/api/users/*`)
//! menggunakan arsitektur *Pure Core, Thin Async Shell* (kompatibel Rust 2021).

use std::sync::atomic::Ordering;

use axum::{
    extract::{Json, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};

use crate::contracts::{M3IngestEnvelope, PlotMeta};
use crate::device::Device;
use crate::http::M2HttpState;
use crate::pipeline::GatewaySnapshot;
use crate::rbac::{
    boleh_lihat_perangkat, otorisasi_aksi_perangkat, parse_basic_auth, parse_bearer_token,
    validasi_akses, Aksi, Role,
};
use crate::retry::BufferedItem;
use crate::user::{
    hapus_user_murni, register_mandiri_murni, reset_password_murni, sinkron_perangkat_user_murni,
    tambah_user_dengan_email_murni, ubah_role_murni, verifikasi_login, User,
};

#[derive(Debug, Serialize, Deserialize)]
pub struct ApiResponse {
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginPayload {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct RegisterUserPayload {
    pub username: String,
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ForgotPasswordPayload {
    pub username: String,
    pub email: String,
    pub new_password: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LoginResponse {
    pub success: bool,
    pub message: String,
    pub token: Option<String>,
    pub user: Option<User>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DeviceView {
    pub id: String,
    pub nama: String,
    pub tipe: String,
    pub sampling_interval_sec: u64,
    pub owner: Option<String>,
    pub plot: Option<PlotMeta>,
    pub device_token: Option<String>,
    pub last_timestamp_sec: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StateView {
    pub current_user: User,
    pub network_online: bool,
    pub devices: Vec<DeviceView>,
    pub offline_buffer: Vec<BufferedItem>,
    pub m3_sink_records: Vec<M3IngestEnvelope>,
    pub users: Vec<User>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateIntervalPayload {
    pub device_id: String,
    pub interval_sec: u64,
}

#[derive(Debug, Deserialize)]
pub struct RegisterDevicePayload {
    pub device_id: String,
    pub nama: String,
    pub tipe: String,
    pub initial_interval_sec: Option<u64>,
    pub owner_username: String,
    pub plot_meta: PlotMeta,
}

#[derive(Debug, Deserialize)]
pub struct UpdateOwnerPayload {
    pub device_id: String,
    pub new_owner_username: String,
}

#[derive(Debug, Deserialize)]
pub struct DeleteDevicePayload {
    pub device_id: String,
}

#[derive(Debug, Deserialize)]
pub struct AddUserPayload {
    pub username: String,
    #[serde(default)]
    pub email: Option<String>,
    pub password: String,
    pub role: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserRolePayload {
    pub username: String,
    pub new_role: String,
}

#[derive(Debug, Deserialize)]
pub struct DeleteUserPayload {
    pub username: String,
}

pub fn build_rbac_routes() -> Router<M2HttpState> {
    Router::new()
        .route("/api/auth/login", post(login_handler))
        .route("/api/auth/register", post(register_handler))
        .route("/api/auth/forgot-password", post(forgot_password_handler))
        .route("/api/auth/logout", post(logout_handler))
        .route("/api/state", get(get_state_handler))
        .route("/api/devices/interval", post(update_interval_handler))
        .route("/api/devices/register", post(register_device_handler))
        .route("/api/devices/owner", post(update_device_owner_handler))
        .route("/api/devices/delete", post(delete_device_handler))
        .route("/api/users/add", post(add_user_handler))
        .route("/api/users/role", post(update_user_role_handler))
        .route("/api/users/delete", post(delete_user_handler))
}

#[allow(clippy::result_large_err)]
fn authenticate_headers(
    headers: &HeaderMap,
    state: &M2HttpState,
) -> Result<User, (StatusCode, Json<ApiResponse>)> {
    let auth_str = headers
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse {
                    success: false,
                    message: "Autentikasi diperlukan: silakan login terlebih dahulu".to_string(),
                }),
            )
        })?;

    if let Some(token) = parse_bearer_token(auth_str) {
        let maybe_username = state
            .sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(token).cloned());
        if let Some(username) = maybe_username {
            let guard = state.snapshot.lock().unwrap();
            if let Some(user) = guard.users.iter().find(|u| u.username == username) {
                return Ok(user.clone());
            }
        }
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                success: false,
                message: "Sesi login tidak valid atau telah berakhir".to_string(),
            }),
        ));
    }

    if let Some((username, password)) = parse_basic_auth(auth_str) {
        let guard = state.snapshot.lock().unwrap();
        return match verifikasi_login(&guard.users, &username, &password) {
            Ok(user) => Ok(user.clone()),
            Err(msg) => Err((
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse {
                    success: false,
                    message: msg,
                }),
            )),
        };
    }

    Err((
        StatusCode::UNAUTHORIZED,
        Json(ApiResponse {
            success: false,
            message: "Format header Authorization tidak dikenali".to_string(),
        }),
    ))
}

fn issue_session_token(state: &M2HttpState, username: &str) -> String {
    let n = state.session_counter.fetch_add(1, Ordering::Relaxed);
    let token = format!("sess-{n}-{username}");
    state
        .sessions
        .lock()
        .unwrap()
        .insert(token.clone(), username.to_string());
    token
}

pub async fn login_handler(
    State(state): State<M2HttpState>,
    Json(payload): Json<LoginPayload>,
) -> impl IntoResponse {
    let verified_user = {
        let guard = state.snapshot.lock().unwrap();
        verifikasi_login(&guard.users, &payload.username, &payload.password).cloned()
    };

    match verified_user {
        Ok(user) => {
            let token = issue_session_token(&state, &user.username);
            (
                StatusCode::OK,
                Json(LoginResponse {
                    success: true,
                    message: format!("Berhasil masuk sebagai '{}'", user.username),
                    token: Some(token),
                    user: Some(user),
                }),
            )
        }
        Err(err_msg) => (
            StatusCode::UNAUTHORIZED,
            Json(LoginResponse {
                success: false,
                message: err_msg,
                token: None,
                user: None,
            }),
        ),
    }
}

pub async fn register_handler(
    State(state): State<M2HttpState>,
    Json(payload): Json<RegisterUserPayload>,
) -> impl IntoResponse {
    let hasil = {
        let mut guard = state.snapshot.lock().unwrap();
        register_mandiri_murni(
            &guard.users,
            &payload.username,
            &payload.email,
            &payload.password,
            payload.role.as_deref(),
        )
        .map(|added| {
            let synced = sinkron_perangkat_user_murni(&added, &guard.kepemilikan);
            let created = synced
                .iter()
                .find(|u| u.username.eq_ignore_ascii_case(payload.username.trim()))
                .cloned();
            *guard = GatewaySnapshot {
                users: synced,
                ..guard.clone()
            };
            created
        })
    };

    match hasil {
        Ok(Some(user)) => {
            let token = issue_session_token(&state, &user.username);
            (
                StatusCode::CREATED,
                Json(LoginResponse {
                    success: true,
                    message: format!("Pendaftaran akun '{}' berhasil", user.username),
                    token: Some(token),
                    user: Some(user),
                }),
            )
        }
        Ok(None) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(LoginResponse {
                success: false,
                message: "Gagal memuat akun yang baru didaftarkan".to_string(),
                token: None,
                user: None,
            }),
        ),
        Err(err_msg) => {
            let status = if err_msg.contains("Admin") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            (
                status,
                Json(LoginResponse {
                    success: false,
                    message: err_msg,
                    token: None,
                    user: None,
                }),
            )
        }
    }
}

pub async fn forgot_password_handler(
    State(state): State<M2HttpState>,
    Json(payload): Json<ForgotPasswordPayload>,
) -> impl IntoResponse {
    let hasil = {
        let mut guard = state.snapshot.lock().unwrap();
        reset_password_murni(
            &guard.users,
            &payload.username,
            &payload.email,
            &payload.new_password,
        )
        .map(|updated_users| {
            *guard = GatewaySnapshot {
                users: updated_users,
                ..guard.clone()
            };
        })
    };

    match hasil {
        Ok(()) => (
            StatusCode::OK,
            Json(ApiResponse {
                success: true,
                message: "Password berhasil diperbarui. Silakan masuk dengan password baru."
                    .to_string(),
            }),
        ),
        Err(err_msg) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: err_msg,
            }),
        ),
    }
}

pub async fn logout_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Some(auth_str) = headers.get("Authorization").and_then(|v| v.to_str().ok()) {
        if let Some(token) = parse_bearer_token(auth_str) {
            state.sessions.lock().unwrap().remove(token);
        }
    }
    Json(ApiResponse {
        success: true,
        message: "Sesi berhasil diakhiri".to_string(),
    })
}

pub async fn get_state_handler(State(state): State<M2HttpState>, headers: HeaderMap) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let snap = state.snapshot.lock().unwrap().clone();
    let devices: Vec<DeviceView> = snap
        .registry
        .daftar_semua()
        .into_iter()
        .filter(|d| {
            let owner = snap.kepemilikan.pemilik(&d.id).map(String::as_str);
            boleh_lihat_perangkat(&user.role, &user.username, owner)
        })
        .map(|d| {
            let owner = snap.kepemilikan.pemilik(&d.id).cloned();
            let plot = snap.kepemilikan.plot_of(&d.id).cloned();
            let last_timestamp_sec = snap.last_sampling_time.get(&d.id).copied();
            let device_token = match user.role {
                Role::Admin | Role::Operator => Some(d.device_token),
                Role::Viewer => None,
            };
            DeviceView {
                id: d.id,
                nama: d.nama,
                tipe: d.tipe,
                sampling_interval_sec: d.sampling_interval_sec,
                owner,
                plot,
                device_token,
                last_timestamp_sec,
            }
        })
        .collect();

    let offline_buffer = snap
        .offline_buffer
        .into_iter()
        .filter(|b| {
            let owner = snap
                .kepemilikan
                .pemilik(&b.raw.device_id)
                .map(String::as_str);
            boleh_lihat_perangkat(&user.role, &user.username, owner)
        })
        .collect();

    let m3_sink_records = snap
        .m3_sink_records
        .into_iter()
        .filter(|rec| {
            let owner = snap
                .kepemilikan
                .pemilik(&rec.reading.device_id)
                .map(String::as_str);
            boleh_lihat_perangkat(&user.role, &user.username, owner)
        })
        .collect();

    let users = if validasi_akses(&user.role, &Aksi::KelolaUser) {
        snap.users
    } else {
        vec![]
    };

    (
        StatusCode::OK,
        Json(StateView {
            current_user: user,
            network_online: snap.network_online,
            devices,
            offline_buffer,
            m3_sink_records,
            users,
        }),
    )
        .into_response()
}

pub async fn update_interval_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateIntervalPayload>,
) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let mut guard = state.snapshot.lock().unwrap();
    if let Err(err_msg) = otorisasi_aksi_perangkat(
        &user.username,
        &user.role,
        &Aksi::Kontrol,
        &payload.device_id,
        &guard.kepemilikan,
    ) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: err_msg,
            }),
        )
            .into_response();
    }

    match guard
        .registry
        .ubah_interval_murni(&payload.device_id, payload.interval_sec)
    {
        Ok(next_reg) => {
            *guard = GatewaySnapshot {
                registry: next_reg,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Jeda kirim '{}' berhasil diubah menjadi {} detik",
                        payload.device_id, payload.interval_sec
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

pub async fn register_device_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(payload): Json<RegisterDevicePayload>,
) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::Registrasi) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat menambahkan alat baru".to_string(),
            }),
        )
            .into_response();
    }

    let owner_clean = payload.owner_username.trim().to_string();
    let init_interval = payload.initial_interval_sec.unwrap_or(15);
    let provisioned = match Device::provision(
        &payload.device_id,
        &payload.nama,
        &payload.tipe,
        init_interval,
    ) {
        Ok(d) => d,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse {
                    success: false,
                    message: e,
                }),
            )
                .into_response();
        }
    };

    let device_id_clean = payload.device_id.trim().to_string();
    let device_name_clean = payload.nama.trim().to_string();
    let plot_for_hook = payload.plot_meta.clone();

    let outcome = {
        let mut guard = state.snapshot.lock().unwrap();
        if !guard.users.iter().any(|u| u.username == owner_clean) {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse {
                    success: false,
                    message: format!("Pengguna pemilik '{owner_clean}' belum terdaftar"),
                }),
            )
                .into_response();
        }
        match guard.registry.registrasi_murni(provisioned) {
            Ok(next_reg) => {
                let next_kep = guard.kepemilikan.tetapkan_lengkap_murni(
                    &device_id_clean,
                    &owner_clean,
                    payload.plot_meta,
                );
                let next_users = sinkron_perangkat_user_murni(&guard.users, &next_kep);
                *guard = GatewaySnapshot {
                    registry: next_reg,
                    kepemilikan: next_kep,
                    users: next_users,
                    ..guard.clone()
                };
                Ok(format!(
                    "Alat '{device_id_clean}' berhasil ditambahkan untuk '{owner_clean}'"
                ))
            }
            Err(e) => Err(e),
        }
    };

    match outcome {
        Ok(msg) => {
            if let Some(hook) = &state.provision_hook {
                hook.on_device_provisioned(&device_id_clean, &device_name_clean, &plot_for_hook)
                    .await;
            }
            (
                StatusCode::CREATED,
                Json(ApiResponse {
                    success: true,
                    message: msg,
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

pub async fn update_device_owner_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateOwnerPayload>,
) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::Registrasi) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang berhak memindahkan pemilik alat"
                    .to_string(),
            }),
        )
            .into_response();
    }

    let mut guard = state.snapshot.lock().unwrap();
    let new_owner = payload.new_owner_username.trim();
    if !guard.users.iter().any(|u| u.username == new_owner) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!("Pengguna '{new_owner}' tidak ditemukan"),
            }),
        )
            .into_response();
    }

    match guard
        .kepemilikan
        .ubah_pemilik_murni(&payload.device_id, new_owner)
    {
        Ok(next_kep) => {
            let next_users = sinkron_perangkat_user_murni(&guard.users, &next_kep);
            *guard = GatewaySnapshot {
                kepemilikan: next_kep,
                users: next_users,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Pemilik alat '{}' berhasil dipindahkan ke '{}'",
                        payload.device_id, new_owner
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

pub async fn delete_device_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(payload): Json<DeleteDevicePayload>,
) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::Hapus) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang berhak menghapus alat".to_string(),
            }),
        )
            .into_response();
    }

    let mut guard = state.snapshot.lock().unwrap();
    match guard.registry.hapus_murni(&payload.device_id) {
        Ok(next_reg) => {
            let next_kep = guard.kepemilikan.hapus_pemetaan_murni(&payload.device_id);
            let next_users = sinkron_perangkat_user_murni(&guard.users, &next_kep);
            *guard = GatewaySnapshot {
                registry: next_reg,
                kepemilikan: next_kep,
                users: next_users,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!("Alat '{}' berhasil dihapus", payload.device_id),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

pub async fn add_user_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(payload): Json<AddUserPayload>,
) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::KelolaUser) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat menambah akun".to_string(),
            }),
        )
            .into_response();
    }

    let Some(role) = Role::from_str_role(&payload.role) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: "Peran tidak valid (pilih Petani, Peneliti, atau Admin)".to_string(),
            }),
        )
            .into_response();
    };

    let mut guard = state.snapshot.lock().unwrap();
    match tambah_user_dengan_email_murni(
        &guard.users,
        &payload.username,
        payload.email.as_deref(),
        &payload.password,
        role,
    ) {
        Ok(added_users) => {
            let synced_users = sinkron_perangkat_user_murni(&added_users, &guard.kepemilikan);
            *guard = GatewaySnapshot {
                users: synced_users,
                ..guard.clone()
            };
            (
                StatusCode::CREATED,
                Json(ApiResponse {
                    success: true,
                    message: format!("Akun '{}' berhasil ditambahkan", payload.username.trim()),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

pub async fn update_user_role_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateUserRolePayload>,
) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::KelolaUser) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat mengubah peran".to_string(),
            }),
        )
            .into_response();
    }

    let Some(new_role) = Role::from_str_role(&payload.new_role) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: "Peran tidak valid".to_string(),
            }),
        )
            .into_response();
    };

    let mut guard = state.snapshot.lock().unwrap();
    match ubah_role_murni(&guard.users, payload.username.trim(), new_role) {
        Ok(next_users) => {
            *guard = GatewaySnapshot {
                users: next_users,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!("Peran '{}' berhasil diperbarui", payload.username.trim()),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

pub async fn delete_user_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(payload): Json<DeleteUserPayload>,
) -> Response {
    let user = match authenticate_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::KelolaUser) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat menghapus akun".to_string(),
            }),
        )
            .into_response();
    }

    let target = payload.username.trim();
    let mut guard = state.snapshot.lock().unwrap();
    let owned_devices = guard.kepemilikan.perangkat_milik(target);
    if !owned_devices.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!(
                    "Akun '{target}' masih memiliki alat aktif ({}). Pindahkan pemilik atau hapus alat terlebih dahulu.",
                    owned_devices.join(", ")
                ),
            }),
        )
            .into_response();
    }

    match hapus_user_murni(&guard.users, target) {
        Ok(next_users) => {
            *guard = GatewaySnapshot {
                users: next_users,
                ..guard.clone()
            };
            drop(guard);
            state
                .sessions
                .lock()
                .unwrap()
                .retain(|_, u_name| u_name != target);
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!("Akun '{target}' berhasil dihapus"),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}
