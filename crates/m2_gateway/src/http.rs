//! HTTP Listener Axum untuk menerima snapshot JSON langsung dari ESP32 Firmware Modul 1.
//!
//! Endpoint utama: `POST /api/v1/m2/snapshot` (default listen di `0.0.0.0:8080`).

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::{Json, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use serde::Serialize;

use crate::contracts::M1Snapshot;
use crate::device::Registry;
use crate::pipeline::{process_sensor_event_with_protocol_pure, GatewaySnapshot, PipelineOutcome};

#[derive(Clone)]
pub struct M2HttpState {
    pub snapshot: Arc<Mutex<GatewaySnapshot>>,
    pub seq: Arc<AtomicU64>,
}

impl M2HttpState {
    pub fn new(snapshot: GatewaySnapshot) -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(snapshot)),
            seq: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn new_default() -> Self {
        Self::new(GatewaySnapshot::initial_seed())
    }
}

#[derive(Debug, Serialize)]
pub struct M2SnapshotAck {
    pub success: bool,
    pub device_id: String,
    pub event_id: String,
    pub ts: String,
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

/// Membangun router Axum untuk endpoint `POST /api/v1/m2/snapshot`.
pub fn build_router(state: M2HttpState) -> Router {
    Router::new()
        .route("/api/v1/m2/snapshot", post(post_m1_snapshot_handler))
        .with_state(state)
}

/// Menjalankan HTTP listener Modul 2 pada alamat tertentu (misal `"0.0.0.0:8080"`).
pub async fn serve(addr: &str) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let app = build_router(M2HttpState::new_default());
    println!("m2_gateway HTTP listener aktif di http://{addr}/api/v1/m2/snapshot");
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

    let mut guard = state.snapshot.lock().unwrap();
    let device_id = resolve_registered_device_id(&guard.registry, &raw_device_id);
    let event_id = format!("esp32-{device_id}-c{}-{now_secs}-{seq}", snapshot.cycle);
    let raw = snapshot.into_raw_reading(&event_id, &device_id, &ts, now_secs);

    let (next_snapshot, outcome) = process_sensor_event_with_protocol_pure(&guard, raw, "M1-HTTP");
    *guard = next_snapshot;

    match outcome {
        PipelineOutcome::ForwardedToM3 { message, .. } => (
            StatusCode::OK,
            Json(M2SnapshotAck {
                success: true,
                device_id,
                event_id,
                ts,
                message,
            }),
        )
            .into_response(),
        PipelineOutcome::BufferedOffline { message, .. } => (
            StatusCode::ACCEPTED,
            Json(M2SnapshotAck {
                success: true,
                device_id,
                event_id,
                ts,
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
                    message: reason,
                }),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;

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

        // Simulasikan payload timeout/null (pastikan interval tidak memblokir dengan menghapus last_sampling_time)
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

        let _ = Request::builder().uri("/api/v1/m2/snapshot");
    }
}
