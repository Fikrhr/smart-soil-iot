//! Jembatan Integrasi HTTP Modul 2 -> Modul 3 (`m3_platform` / Database ORM).
//!
//! Arsitektur *Pure Core, Thin Async Shell*:
//! - **Pure Core**: Pemetaan UUID deterministik RFC 4122, konversi & clamping rentang fisik
//!   `SoilReading` agar lolos `validate_reading` M3 tanpa kehilangan `QualityFlag::Bad`,
//!   serta parser URL & HTTP/1.1 response tanpa `mut`.
//! - **Async Shell**: Pengiriman `POST /api/v1/readings` & `POST /api/v1/readings/batch`,
//!   resolusi otomatis `external_id` (`esp32-gambut-01` <-> `ESP32-GAMBUT-01`) melalui
//!   `GET /api/v1/devices` & `POST /api/v1/plots`, serta *exponential backoff retry* (`crate::retry`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::contracts::{M3IngestEnvelope, NutrientCategory, PlotMeta, QualityFlag, SoilReading};
use crate::retry::{hitung_backoff_ms, should_retry};

/// Payload JSON `SoilReading` yang sesuai 100% dengan kontrak `POST /api/v1/readings` Modul 3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M3WireSoilReading {
    pub device_id: String,
    pub plot_id: String,
    pub ts: String,
    pub moisture_pct: f32,
    pub temperature_c: f32,
    pub npk_pct: f32,
    pub npk_category: NutrientCategory,
    pub ph: f32,
    pub ec_ms_cm: f32,
    pub quality: QualityFlag,
}

#[derive(Debug, Deserialize)]
struct M3DeviceMetaWire {
    device_id: String,
    #[serde(default)]
    external_id: Option<String>,
    #[serde(default)]
    plot_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct M3PlotMetaWire {
    plot_id: String,
    name: String,
}

#[derive(Debug, Serialize)]
struct M3NewPlotWire<'a> {
    name: &'a str,
    area_ha: Option<f64>,
    plant: Option<&'a str>,
}

/// Fungsi murni (tanpa `mut`): Menghasilkan UUID v4 deterministik (RFC 4122) dari string ID
/// menggunakan dua hash FNV-1a 64-bit melalui `.fold()`.
pub fn deterministic_uuid_from_slug(slug: &str) -> String {
    let clean = slug.trim().to_ascii_lowercase();
    let h1 = clean.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |acc, b| {
        (acc ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let h2 = clean
        .bytes()
        .rev()
        .fold(0x8422_2325_cbf2_9ce4_u64, |acc, b| {
            (acc ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });

    let time_low = (h1 >> 32) as u32;
    let time_mid = ((h1 >> 16) & 0xffff) as u16;
    let time_hi_and_version = ((h1 & 0x0fff) as u16) | 0x4000;
    let clock_seq = (((h2 >> 48) & 0x3fff) as u16) | 0x8000;
    let node = h2 & 0x0000_ffff_ffff_ffff;

    format!("{time_low:08x}-{time_mid:04x}-{time_hi_and_version:04x}-{clock_seq:04x}-{node:012x}")
}

/// Fungsi murni: Menormalkan angka ke dalam rentang penyimpanan database M3 (`validate_reading`),
/// sembari tetap mempertahankan `QualityFlag::Bad` agar pembacaan sensor bermasalah tetap tercatat
/// pada metrik kesehatan sensor (`unusable_ratio`) di Modul 3.
fn clamp_finite(value: f32, lo: f32, hi: f32) -> f32 {
    if value.is_finite() {
        value.clamp(lo, hi)
    } else {
        lo
    }
}

/// Fungsi murni: Mengonversi [`SoilReading`] Modul 2 menjadi [`M3WireSoilReading`] ber-UUID Modul 3.
pub fn to_m3_wire_reading(
    reading: &SoilReading,
    device_uuid: &str,
    plot_uuid: &str,
) -> M3WireSoilReading {
    M3WireSoilReading {
        device_id: device_uuid.to_string(),
        plot_id: plot_uuid.to_string(),
        ts: reading.ts.clone(),
        moisture_pct: clamp_finite(reading.moisture_pct, 0.0, 100.0),
        temperature_c: clamp_finite(reading.temperature_c, -20.0, 80.0),
        npk_pct: clamp_finite(reading.npk_pct, 0.0, 100.0),
        npk_category: reading.npk_category,
        ph: clamp_finite(reading.ph, 0.0, 14.0),
        ec_ms_cm: clamp_finite(reading.ec_ms_cm, 0.0, 50.0),
        quality: reading.quality,
    }
}

/// Fungsi murni: Mem-parsing `M3_BASE_URL` (contoh `"http://127.0.0.1:3000"`) menjadi `(host, port)`.
pub fn parse_http_base_url(base_url: &str) -> Result<(String, u16), String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("URL Modul 3 kosong".to_string());
    }
    let without_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("HTTP://"))
        .unwrap_or(trimmed);
    let host_port = without_scheme
        .split('/')
        .next()
        .unwrap_or(without_scheme)
        .trim();

    if let Some((host, port_str)) = host_port.rsplit_once(':') {
        let port = port_str
            .parse::<u16>()
            .map_err(|_| format!("Port Modul 3 tidak valid: '{port_str}'"))?;
        if host.trim().is_empty() {
            return Err("Host Modul 3 kosong".to_string());
        }
        return Ok((host.trim().to_string(), port));
    }

    Ok((host_port.to_string(), 80))
}

/// Fungsi murni (tanpa `mut`): Mendekode body `Transfer-Encoding: chunked` jika ada.
fn decode_chunked_body_pure(raw_body: &str) -> String {
    fn step(rem: &str, acc: String) -> String {
        let Some((len_line, rest)) = rem.split_once("\r\n") else {
            return acc;
        };
        let hex_len = len_line.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(hex_len, 16) else {
            return acc;
        };
        if chunk_len == 0 || rest.len() < chunk_len {
            return acc;
        }
        let chunk_str = &rest[..chunk_len];
        let after_chunk = rest.get(chunk_len + 2..).unwrap_or("");
        step(after_chunk, format!("{acc}{chunk_str}"))
    }
    step(raw_body, String::new())
}

/// Fungsi murni: Mem-parsing raw HTTP/1.1 response menjadi `(status_code, body_string)`.
pub fn parse_http_response(raw_resp: &str) -> Option<(u16, String)> {
    let (head, raw_body) = raw_resp.split_once("\r\n\r\n")?;
    let status_line = head.lines().next()?;
    let code_str = status_line.split_whitespace().nth(1)?;
    let status_code = code_str.parse::<u16>().ok()?;

    let is_chunked = head.lines().skip(1).any(|line| {
        line.to_ascii_lowercase().contains("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });

    let body = if is_chunked {
        decode_chunked_body_pure(raw_body)
    } else {
        raw_body.to_string()
    };

    Some((status_code, body))
}

/// Klien forwarder HTTP asinkron dari Modul 2 (`m2_gateway`) ke Modul 3 (`m3_platform`).
#[derive(Clone, Debug)]
pub struct M3Forwarder {
    pub host: String,
    pub port: u16,
    pub api_key: Option<String>,
    pub max_attempts: u32,
    pub base_backoff_ms: u64,
    pub timeout_ms: u64,
    id_cache: Arc<Mutex<HashMap<String, (String, String)>>>,
}

impl M3Forwarder {
    /// Membuat instance `M3Forwarder` dari URL dasar (mis. `"http://127.0.0.1:3000"`).
    pub fn from_base_url(base_url: &str, api_key: Option<String>) -> Result<Self, String> {
        let (host, port) = parse_http_base_url(base_url)?;
        Ok(Self {
            host,
            port,
            api_key: api_key
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty()),
            max_attempts: 3,
            base_backoff_ms: 200,
            timeout_ms: 3_000,
            id_cache: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Membaca konfigurasi dari environment variable `M3_BASE_URL` (default `"http://127.0.0.1:3000"`)
    /// dan opsional `M3_API_KEY`. Set `M3_BASE_URL=off` untuk menonaktifkan forwarder.
    pub fn from_env_or_default() -> Option<Self> {
        let raw_url = std::env::var("M3_BASE_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "http://127.0.0.1:3000".to_string());

        if matches!(
            raw_url.to_ascii_lowercase().as_str(),
            "off" | "none" | "false" | "disabled"
        ) {
            return None;
        }

        let api_key = std::env::var("M3_API_KEY").ok();
        Self::from_base_url(&raw_url, api_key).ok()
    }

    pub fn base_url_string(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    async fn raw_http_request(
        &self,
        method: &str,
        path: &str,
        json_body: Option<&str>,
    ) -> Result<(u16, String), String> {
        let addr = format!("{}:{}", self.host, self.port);
        let timeout_dur = Duration::from_millis(self.timeout_ms);

        let mut stream = tokio::time::timeout(timeout_dur, TcpStream::connect(&addr))
            .await
            .map_err(|_| format!("Timeout koneksi ke Modul 3 ({addr})"))?
            .map_err(|e| format!("Gagal terhubung ke Modul 3 ({addr}): {e}"))?;

        let api_key_header = match &self.api_key {
            Some(key) => format!("x-api-key: {key}\r\n"),
            None => String::new(),
        };

        let req_text = match json_body {
            Some(body) => format!(
                "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAccept: application/json\r\nContent-Type: application/json\r\n{api_key_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
            None => format!(
                "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAccept: application/json\r\n{api_key_header}Connection: close\r\n\r\n"
            ),
        };

        tokio::time::timeout(timeout_dur, stream.write_all(req_text.as_bytes()))
            .await
            .map_err(|_| "Timeout mengirim request ke Modul 3".to_string())?
            .map_err(|e| format!("Gagal menulis ke soket Modul 3: {e}"))?;

        let mut resp_bytes = Vec::new();
        tokio::time::timeout(timeout_dur, stream.read_to_end(&mut resp_bytes))
            .await
            .map_err(|_| "Timeout membaca respons dari Modul 3".to_string())?
            .map_err(|e| format!("Gagal membaca respons Modul 3: {e}"))?;

        let resp_str = String::from_utf8_lossy(&resp_bytes);
        parse_http_response(&resp_str).ok_or_else(|| "Respons HTTP Modul 3 tidak valid".to_string())
    }

    /// Mencocokkan `device_id` M2 (`esp32-gambut-01`) dengan UUID `device_id` & `plot_id` di Modul 3:
    /// 1. Cek `GET /api/v1/devices` di M3 berdasarkan `external_id` (case-insensitive).
    /// 2. Jika belum ada petak di M3, cek `GET /api/v1/plots` atau buat otomatis lewat `POST /api/v1/plots`.
    pub async fn resolve_m3_ids(
        &self,
        m2_device_id: &str,
        plot_meta: &PlotMeta,
    ) -> Result<(String, String), String> {
        let cache_key = m2_device_id.trim().to_ascii_lowercase();
        if let Some(cached) = self.id_cache.lock().unwrap().get(&cache_key).cloned() {
            return Ok(cached);
        }

        let (dev_status, dev_body) = self
            .raw_http_request("GET", "/api/v1/devices", None)
            .await?;
        let matched = (200..300)
            .contains(&dev_status)
            .then(|| serde_json::from_str::<Vec<M3DeviceMetaWire>>(&dev_body).ok())
            .flatten()
            .and_then(|devices| {
                devices.into_iter().find(|d| {
                    d.external_id
                        .as_deref()
                        .is_some_and(|ext| ext.trim().eq_ignore_ascii_case(m2_device_id.trim()))
                        || d.device_id.eq_ignore_ascii_case(m2_device_id.trim())
                })
            });

        let (matched_device_uuid, matched_plot_uuid) = match matched {
            Some(found) => (Some(found.device_id), found.plot_id),
            None => (None, None),
        };

        let plot_uuid = match matched_plot_uuid {
            Some(pid) => pid,
            None => self.resolve_or_create_plot_uuid(plot_meta).await?,
        };
        let device_uuid =
            matched_device_uuid.unwrap_or_else(|| deterministic_uuid_from_slug(m2_device_id));

        let pair = (device_uuid, plot_uuid);
        self.id_cache
            .lock()
            .unwrap()
            .insert(cache_key, pair.clone());
        Ok(pair)
    }

    async fn resolve_or_create_plot_uuid(&self, plot_meta: &PlotMeta) -> Result<String, String> {
        let (st, body) = self.raw_http_request("GET", "/api/v1/plots", None).await?;
        if (200..300).contains(&st) {
            if let Ok(plots) = serde_json::from_str::<Vec<M3PlotMetaWire>>(&body) {
                if let Some(exact) = plots
                    .iter()
                    .find(|p| p.name.trim().eq_ignore_ascii_case(plot_meta.name.trim()))
                {
                    return Ok(exact.plot_id.clone());
                }
                if let Some(first) = plots.into_iter().next() {
                    return Ok(first.plot_id);
                }
            }
        }

        let new_plot = M3NewPlotWire {
            name: plot_meta.name.trim(),
            area_ha: Some(f64::from(plot_meta.area_ha)),
            plant: Some(plot_meta.plant.trim()),
        };
        let payload = serde_json::to_string(&new_plot)
            .map_err(|e| format!("Gagal serialisasi NewPlot M3: {e}"))?;
        let (create_st, create_body) = self
            .raw_http_request("POST", "/api/v1/plots", Some(&payload))
            .await?;

        if (200..300).contains(&create_st) {
            if let Ok(created) = serde_json::from_str::<M3PlotMetaWire>(&create_body) {
                return Ok(created.plot_id);
            }
        }

        Ok(deterministic_uuid_from_slug(&plot_meta.plot_id))
    }

    /// Mengirim satu [`M3IngestEnvelope`] ke `POST /api/v1/readings` Modul 3 lengkap dengan
    /// mekanisme *auto-retry* & *exponential backoff* (`hitung_backoff_ms`).
    pub async fn forward_envelope_with_retry(
        &self,
        envelope: &M3IngestEnvelope,
    ) -> Result<M3WireSoilReading, String> {
        let mut last_err = String::new();

        for attempt in 1..=self.max_attempts {
            match self.try_send_once(envelope).await {
                Ok(wire) => return Ok(wire),
                Err((status_opt, err_msg)) => {
                    last_err = err_msg;
                    if !should_retry(status_opt) {
                        return Err(last_err);
                    }
                    if attempt < self.max_attempts {
                        let wait_ms = hitung_backoff_ms(attempt, self.base_backoff_ms);
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    }
                }
            }
        }

        Err(format!(
            "Gagal meneruskan ke Modul 3 ({}) setelah {}x percobaan: {last_err}",
            self.base_url_string(),
            self.max_attempts
        ))
    }

    async fn try_send_once(
        &self,
        envelope: &M3IngestEnvelope,
    ) -> Result<M3WireSoilReading, (Option<u16>, String)> {
        let (dev_uuid, plot_uuid) = self
            .resolve_m3_ids(&envelope.reading.device_id, &envelope.plot_meta)
            .await
            .map_err(|e| (None, e))?;

        let wire = to_m3_wire_reading(&envelope.reading, &dev_uuid, &plot_uuid);
        let body = serde_json::to_string(&wire)
            .map_err(|e| (Some(400), format!("Gagal serialisasi SoilReading M3: {e}")))?;

        let (status, resp_body) = self
            .raw_http_request("POST", "/api/v1/readings", Some(&body))
            .await
            .map_err(|e| (None, e))?;

        // 200..300 (mis. 202 Accepted) atau 409 Conflict (duplikat idempoten) dianggap sukses tersimpan
        if (200..300).contains(&status) || status == 409 {
            return Ok(wire);
        }

        Err((
            Some(status),
            format!("Modul 3 menolak POST /api/v1/readings (HTTP {status}): {resp_body}"),
        ))
    }

    /// Mengirim kumpulan [`M3IngestEnvelope`] hasil *upload-on-reconnect* ke `POST /api/v1/readings/batch`.
    pub async fn forward_batch(&self, envelopes: &[M3IngestEnvelope]) -> Result<usize, String> {
        if envelopes.is_empty() {
            return Ok(0);
        }
        let mut wire_list = Vec::with_capacity(envelopes.len());
        for env in envelopes {
            let (dev_uuid, plot_uuid) = self
                .resolve_m3_ids(&env.reading.device_id, &env.plot_meta)
                .await?;
            wire_list.push(to_m3_wire_reading(&env.reading, &dev_uuid, &plot_uuid));
        }
        let body = serde_json::to_string(&wire_list)
            .map_err(|e| format!("Gagal serialisasi batch SoilReading M3: {e}"))?;
        let (status, resp_body) = self
            .raw_http_request("POST", "/api/v1/readings/batch", Some(&body))
            .await?;

        if (200..300).contains(&status) {
            Ok(wire_list.len())
        } else {
            Err(format!(
                "Modul 3 menolak POST /api/v1/readings/batch (HTTP {status}): {resp_body}"
            ))
        }
    }
}
