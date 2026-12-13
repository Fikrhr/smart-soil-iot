//! HTTP Listener Axum untuk menerima snapshot JSON langsung dari ESP32 Firmware Modul 1
//! dan meneruskannya secara otomatis ke Database/API Modul 3 (`POST /api/v1/readings`).
//!
//! Endpoint utama M1 -> M2: `POST /api/v1/m2/snapshot` (default listen di `0.0.0.0:8080`).
//! Target otomatis M2 -> M3: `M3_BASE_URL` (default `http://127.0.0.1:3000`).

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use axum::{
    extract::{Json, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use serde::Serialize;

use crate::contracts::{M1Snapshot, M3IngestEnvelope, PlotMeta};
use crate::device::Registry;
use crate::m3_forwarder::M3Forwarder;
use crate::pipeline::{
    flush_offline_buffer_pure, process_sensor_event_with_protocol_pure, GatewaySnapshot,
    PipelineOutcome,
};
use crate::retry::enqueue_after_retry_exhausted;

/// Hook asinkron opsional agar server bersama (`soil_server`) dapat menyinkronkan
/// pendaftaran/penghapusan perangkat M2 langsung ke penyimpanan Modul 3 tanpa
/// `m2_gateway` perlu meng-import crate `m3_platform`.
#[async_trait]
pub trait DeviceProvisionHook: Send + Sync {
    async fn on_device_provisioned(&self, device_id: &str, name: &str, plot: &PlotMeta);
}

#[derive(Clone)]
pub struct M2HttpState {
    pub snapshot: Arc<Mutex<GatewaySnapshot>>,
    pub seq: Arc<AtomicU64>,
    pub m3_forwarder: Option<M3Forwarder>,
    pub sessions: Arc<Mutex<HashMap<String, String>>>,
    pub session_counter: Arc<AtomicU64>,
    pub provision_hook: Option<Arc<dyn DeviceProvisionHook>>,
}

impl M2HttpState {
    pub fn new(snapshot: GatewaySnapshot) -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(snapshot)),
            seq: Arc::new(AtomicU64::new(1)),
            m3_forwarder: None,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            session_counter: Arc::new(AtomicU64::new(1)),
            provision_hook: None,
        }
    }

    pub fn new_default() -> Self {
        Self::new(GatewaySnapshot::initial_seed())
    }

    pub fn with_m3_forwarder(self, forwarder: Option<M3Forwarder>) -> Self {
        Self {
            m3_forwarder: forwarder,
            ..self
        }
    }

    pub fn with_provision_hook(self, hook: Option<Arc<dyn DeviceProvisionHook>>) -> Self {
        Self {
            provision_hook: hook,
            ..self
        }
    }
}

#[derive(Debug, Serialize)]
pub struct M2SnapshotAck {
    pub success: bool,
    pub device_id: String,
    pub event_id: String,
    pub ts: String,
    pub forwarded_to_m3: bool,
    pub message: String,
}

/// Mengonversi epoch detik UTC menjadi string ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn unix_secs_to_iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Mencocokkan `device_id` dari header `X-Device-Id` ke `Registry` (mendukung huruf besar/kecil).
pub fn resolve_registered_device_id(registry: &Registry, requested: &str) -> String {
    let trimmed = requested.trim();
    if registry.cari(trimmed).is_some() {
        return trimmed.to_string();
    }
    registry
        .daftar_semua()
        .into_iter()
        .find(|d| d.id.eq_ignore_ascii_case(trimmed))
        .map(|d| d.id)
        .unwrap_or_else(|| trimmed.to_string())
}

/// Membangun router Axum Modul 2 (`POST /api/v1/m2/snapshot` + Auth/RBAC `/api/auth/*`, `/api/state`, `/api/devices/*`, `/api/users/*`).
pub fn build_router(state: M2HttpState) -> Router {
    Router::new()
        .route("/api/v1/m2/snapshot", post(post_m1_snapshot_handler))
        .merge(crate::http_rbac::build_rbac_routes())
        .with_state(state)
}

/// Menjalankan HTTP listener Modul 2 pada alamat tertentu (misal `"0.0.0.0:8080"`),
/// otomatis terhubung ke Modul 3 (`M3_BASE_URL`, default `"http://127.0.0.1:3000"`).
pub async fn serve(addr: &str) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let forwarder = M3Forwarder::from_env_or_default();
    match &forwarder {
        Some(f) => println!(
            "m2_gateway HTTP listener aktif di http://{addr}/api/v1/m2/snapshot -> meneruskan ke Modul 3 ({})",
            f.base_url_string()
        ),
        None => println!(
            "m2_gateway HTTP listener aktif di http://{addr}/api/v1/m2/snapshot (forwarder M3 dinonaktifkan)"
        ),
    }
    let state = M2HttpState::new_default().with_m3_forwarder(forwarder);
    let app = build_router(state);
    axum::serve(listener, app).await
}

pub async fn post_m1_snapshot_handler(
    State(state): State<M2HttpState>,
    headers: HeaderMap,
    Json(snapshot): Json<M1Snapshot>,
) -> Response {
    if snapshot.msg_type != "snapshot" {
        return (
            StatusCode::BAD_REQUEST,
            Json(M2SnapshotAck {
                success: false,
                device_id: String::new(),
                event_id: String::new(),
                ts: String::new(),
                forwarded_to_m3: false,
                message: format!("Tipe pesan '{}' bukan 'snapshot'", snapshot.msg_type),
            }),
        )
            .into_response();
    }

    let raw_device_id = match headers
        .get("x-device-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => id.to_string(),
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(M2SnapshotAck {
                    success: false,
                    device_id: String::new(),
                    event_id: String::new(),
                    ts: String::new(),
                    forwarded_to_m3: false,
                    message: "Header X-Device-Id wajib diisi".to_string(),
                }),
            )
                .into_response();
        }
    };

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let ts = unix_secs_to_iso8601(now_secs);
    let seq = state.seq.fetch_add(1, Ordering::Relaxed);

    let (device_id, event_id, raw_for_buffer, outcome) = {
        let mut guard = state.snapshot.lock().unwrap();
        let device_id = resolve_registered_device_id(&guard.registry, &raw_device_id);
        let event_id = format!("esp32-{device_id}-c{}-{now_secs}-{seq}", snapshot.cycle);
        let raw = snapshot.into_raw_reading(&event_id, &device_id, &ts, now_secs);
        let (next_snapshot, outcome) =
            process_sensor_event_with_protocol_pure(&guard, raw.clone(), "M1-HTTP");
        *guard = next_snapshot;
        (device_id, event_id, raw, outcome)
    };

    match outcome {
        PipelineOutcome::ForwardedToM3 { envelope, message } => {
            let Some(forwarder) = &state.m3_forwarder else {
                return (
                    StatusCode::OK,
                    Json(M2SnapshotAck {
                        success: true,
                        device_id,
                        event_id,
                        ts,
                        forwarded_to_m3: false,
                        message,
                    }),
                )
                    .into_response();
            };

            // 1. Kirim pembacaan terbaru ke Modul 3 (POST /api/v1/readings)
            match forwarder.forward_envelope_with_retry(&envelope).await {
                Ok(_) => {
                    // 2. Jika sebelumnya ada Offline Buffer yang tertahan karena M3 mati, upload-on-reconnect!
                    let pending_envelopes = drain_offline_buffer_for_m3(&state);
                    let flushed_note = if !pending_envelopes.is_empty() {
                        match forwarder.forward_batch(&pending_envelopes).await {
                            Ok(n) => {
                                format!(" (+{n} antrean Offline Buffer berhasil di-upload ke M3)")
                            }
                            Err(_) => String::new(),
                        }
                    } else {
                        String::new()
                    };

                    (
                        StatusCode::OK,
                        Json(M2SnapshotAck {
                            success: true,
                            device_id,
                            event_id,
                            ts,
                            forwarded_to_m3: true,
                            message: format!(
                                "{message} -> Tersimpan ke Modul 3 ({}){flushed_note}",
                                forwarder.base_url_string()
                            ),
                        }),
                    )
                        .into_response()
                }
                Err(m3_err) => {
                    // Modul 3 sedang offline/unreachable -> amankan di Offline Buffer M2 & balas 202 Accepted ke ESP32
                    let buf_len = {
                        let mut guard = state.snapshot.lock().unwrap();
                        let next_buf = enqueue_after_retry_exhausted(
                            &guard.offline_buffer,
                            raw_for_buffer,
                            "M2->M3-HTTP",
                            forwarder.max_attempts,
                            forwarder.base_backoff_ms,
                        );
                        let count = next_buf.len();
                        guard.offline_buffer = next_buf;
                        count
                    };

                    (
                        StatusCode::ACCEPTED,
                        Json(M2SnapshotAck {
                            success: true,
                            device_id,
                            event_id,
                            ts,
                            forwarded_to_m3: false,
                            message: format!(
                                "{m3_err} -> Data aman di Offline Buffer M2 (antrean: {buf_len})"
                            ),
                        }),
                    )
                        .into_response()
                }
            }
        }
        PipelineOutcome::BufferedOffline { message, .. } => (
            StatusCode::ACCEPTED,
            Json(M2SnapshotAck {
                success: true,
                device_id,
                event_id,
                ts,
                forwarded_to_m3: false,
                message,
            }),
        )
            .into_response(),
        PipelineOutcome::Rejected { code, reason } => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            (
                status,
                Json(M2SnapshotAck {
                    success: false,
                    device_id,
                    event_id,
                    ts,
                    forwarded_to_m3: false,
                    message: reason,
                }),
            )
                .into_response()
        }
    }
}

fn drain_offline_buffer_for_m3(state: &M2HttpState) -> Vec<M3IngestEnvelope> {
    let mut guard = state.snapshot.lock().unwrap();
    if guard.offline_buffer.is_empty() {
        return Vec::new();
    }
    let buffered_items = guard.offline_buffer.clone();
    let (flushed_snap, outcomes) = flush_offline_buffer_pure(&guard);
    *guard = flushed_snap;

    let from_outcomes: Vec<M3IngestEnvelope> = outcomes
        .into_iter()
        .filter_map(|o| match o {
            PipelineOutcome::ForwardedToM3 { envelope, .. } => Some(envelope),
            _ => None,
        })
        .collect();

    if !from_outcomes.is_empty() {
        return from_outcomes;
    }

    // Jika item sudah tercatat di `m3_sink_records` saat pertama diterima, ambil envelope-nya dari riwayat
    buffered_items
        .into_iter()
        .filter_map(|item| {
            guard
                .m3_sink_records
                .iter()
                .find(|env| {
                    env.reading.device_id == item.raw.device_id && env.reading.ts == item.raw.ts
                })
                .cloned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::m3_forwarder::M3WireSoilReading;
    use axum::routing::get;
    use serde_json::json;

    #[tokio::test]
    async fn test_m1_snapshot_endpoint_normal_and_timeout_null() {
        let state = M2HttpState::new_default();

        let body_ok = r#"{"type":"snapshot","cycle":1,"soil_moisture":{"status":"ok","raw":1410,"pct":65.0},"temperature":{"status":"ok","c":27.25},"npk":{"status":"ok","category_code":2,"category":"ideal","npk_pct":50.0},"ph":{"status":"ok","raw_12bit":1500,"adc_10bit":375,"value":4.0},"tds_ec":{"status":"ok","raw_12bit":900,"voltage":0.832,"ec_ms_cm":0.512,"tds_ppm":256.0,"temp_compensated":true}}"#;
        let mut headers = HeaderMap::new();
        headers.insert("x-device-id", "esp32-gambut-01".parse().unwrap());

        let resp1 = post_m1_snapshot_handler(
            State(state.clone()),
            headers.clone(),
            Json(serde_json::from_str(body_ok).unwrap()),
        )
        .await;
        assert_eq!(resp1.status(), StatusCode::OK);

        {
            let mut g = state.snapshot.lock().unwrap();
            g.last_sampling_time.clear();
        }
        let body_err = r#"{"type":"snapshot","cycle":2,"soil_moisture":{"status":"ok","raw":2700,"pct":8.5},"temperature":{"status":"ok","c":28.10},"npk":{"status":"timeout","category_code":null,"category":null,"npk_pct":null},"ph":{"status":"ok","raw_12bit":1600,"adc_10bit":400,"value":3.4},"tds_ec":{"status":"ok","raw_12bit":1900,"voltage":1.630,"ec_ms_cm":2.450,"tds_ppm":1225.0,"temp_compensated":true}}"#;
        let resp2 = post_m1_snapshot_handler(
            State(state.clone()),
            headers,
            Json(serde_json::from_str(body_err).unwrap()),
        )
        .await;
        assert_eq!(resp2.status(), StatusCode::OK);

        let guard = state.snapshot.lock().unwrap();
        assert_eq!(guard.m3_sink_records.len(), 2);
        assert!(guard.m3_sink_records[1].buzzer_alarm_active);
    }

    #[tokio::test]
    async fn test_m1_to_m2_to_m3_live_forwarding_and_offline_buffer() {
        let received_m3: Arc<Mutex<Vec<M3WireSoilReading>>> = Arc::new(Mutex::new(Vec::new()));
        let store_single = received_m3.clone();
        let store_batch = received_m3.clone();

        let dev_uuid = "11111111-1111-4111-8111-111111111111";
        let plot_uuid = "22222222-2222-4222-8222-222222222222";

        let mock_m3 = Router::new()
            .route(
                "/api/v1/devices",
                get(move || async move {
                    Json(json!([{
                        "device_id": dev_uuid,
                        "external_id": "ESP32-GAMBUT-01",
                        "name": "Node Sensor Gambut Blok A",
                        "region": "Kalimantan",
                        "plot_id": plot_uuid,
                        "plant": "nanas"
                    }]))
                }),
            )
            .route(
                "/api/v1/readings",
                post(move |Json(r): Json<M3WireSoilReading>| {
                    let s = store_single.clone();
                    async move {
                        s.lock().unwrap().push(r);
                        (StatusCode::ACCEPTED, Json(json!({ "inserted": true })))
                    }
                }),
            )
            .route(
                "/api/v1/readings/batch",
                post(move |Json(rs): Json<Vec<M3WireSoilReading>>| {
                    let s = store_batch.clone();
                    async move {
                        let n = rs.len();
                        s.lock().unwrap().extend(rs);
                        (StatusCode::OK, Json(json!({ "inserted": n })))
                    }
                }),
            );

        let m3_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let m3_addr = m3_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(m3_listener, mock_m3).await;
        });

        // 1. Uji saat M3 mati (port tertutup) -> M2 harus menyimpan ke Offline Buffer & balas 202 Accepted
        let mut offline_fwd = M3Forwarder::from_base_url("http://127.0.0.1:9", None).unwrap();
        offline_fwd.max_attempts = 1;
        offline_fwd.timeout_ms = 200;
        let state_off = M2HttpState::new_default().with_m3_forwarder(Some(offline_fwd));

        let mut headers = HeaderMap::new();
        headers.insert("x-device-id", "esp32-gambut-01".parse().unwrap());
        let snap1_json = r#"{"type":"snapshot","cycle":1,"soil_moisture":{"status":"ok","raw":1410,"pct":65.0},"temperature":{"status":"ok","c":27.25},"npk":{"status":"ok","category_code":2,"category":"ideal","npk_pct":50.0},"ph":{"status":"ok","raw_12bit":1500,"adc_10bit":375,"value":4.0},"tds_ec":{"status":"ok","raw_12bit":900,"voltage":0.832,"ec_ms_cm":0.512,"tds_ppm":256.0,"temp_compensated":true}}"#;
        let resp_off = post_m1_snapshot_handler(
            State(state_off.clone()),
            headers.clone(),
            Json(serde_json::from_str(snap1_json).unwrap()),
        )
        .await;
        assert_eq!(resp_off.status(), StatusCode::ACCEPTED);
        assert_eq!(state_off.snapshot.lock().unwrap().offline_buffer.len(), 1);

        // 2. Sekarang sambungkan ke server M3 yang hidup -> data baru + antrean Offline Buffer otomatis masuk ke M3!
        {
            let mut g = state_off.snapshot.lock().unwrap();
            g.last_sampling_time.clear();
        }
        let online_fwd = M3Forwarder::from_base_url(&format!("http://{m3_addr}"), None).unwrap();
        let state_on = state_off.with_m3_forwarder(Some(online_fwd));

        let snap2_timeout_json = r#"{"type":"snapshot","cycle":2,"soil_moisture":{"status":"ok","raw":2700,"pct":8.5},"temperature":{"status":"ok","c":28.10},"npk":{"status":"timeout","category_code":null,"category":null,"npk_pct":null},"ph":{"status":"ok","raw_12bit":1600,"adc_10bit":400,"value":3.4},"tds_ec":{"status":"ok","raw_12bit":1900,"voltage":1.630,"ec_ms_cm":2.450,"tds_ppm":1225.0,"temp_compensated":true}}"#;
        let resp_on = post_m1_snapshot_handler(
            State(state_on.clone()),
            headers,
            Json(serde_json::from_str(snap2_timeout_json).unwrap()),
        )
        .await;
        assert_eq!(resp_on.status(), StatusCode::OK);
        assert!(state_on.snapshot.lock().unwrap().offline_buffer.is_empty());

        let m3_records = received_m3.lock().unwrap();
        assert_eq!(m3_records.len(), 2);
        assert!(m3_records
            .iter()
            .all(|r| r.device_id == dev_uuid && r.plot_id == plot_uuid));
        assert_eq!(m3_records[0].quality, crate::contracts::QualityFlag::Bad);
        assert!((m3_records[0].npk_pct - 0.0).abs() < 1e-5);
        assert_eq!(m3_records[1].quality, crate::contracts::QualityFlag::Good);
    }
}
