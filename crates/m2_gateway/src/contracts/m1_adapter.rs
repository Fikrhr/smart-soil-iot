// ============================================================================
// FILE: src/contracts/m1_adapter.rs
// STATUS: ADAPTER & KONVERTER DATA FIRMWARE ESP32 MODUL 1 (`firmware/src/protocol.rs`)
// ============================================================================

use super::RawReading;
use serde::{Deserialize, Serialize};

/// Pembacaan kelembapan dari JSON snapshot firmware ESP32 Modul 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M1Moisture {
    pub status: String,
    pub raw: u16,
    #[serde(default)]
    pub pct: Option<f32>,
}

/// Pembacaan suhu DS18B20 dari JSON snapshot firmware ESP32 Modul 1 (`c` bernilai `None` saat `"error"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M1Temperature {
    pub status: String,
    #[serde(default)]
    pub c: Option<f32>,
}

/// Pembacaan NPK Serial dari JSON snapshot firmware ESP32 Modul 1 (seluruh nilai `None` saat `"timeout"`).
/// Mendukung field terbaru firmware M1 (`npk_pct`) maupun format lama (`value`, `index`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M1Npk {
    pub status: String,
    #[serde(default)]
    pub category_code: Option<u8>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub npk_pct: Option<f32>,
    #[serde(default)]
    pub value: Option<f32>,
    #[serde(default)]
    pub index: Option<f32>,
}

/// Pembacaan pH DMS dari JSON snapshot firmware ESP32 Modul 1 (`value` bernilai `None` saat `"out_of_range"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M1Ph {
    pub status: String,
    pub raw_12bit: u16,
    pub adc_10bit: u16,
    #[serde(default)]
    pub value: Option<f32>,
}

/// Pembacaan TDS/EC dari JSON snapshot firmware ESP32 Modul 1.
/// Mendukung format terbaru M1 (`ec_ms_cm` dalam mS/cm) maupun format lama (`ec_us_cm` dalam µS/cm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M1TdsEc {
    pub status: String,
    pub raw_12bit: u16,
    #[serde(default)]
    pub voltage: Option<f32>,
    #[serde(default)]
    pub ec_ms_cm: Option<f32>,
    #[serde(default)]
    pub ec_us_cm: Option<f32>,
    #[serde(default)]
    pub tds_ppm: Option<f32>,
    pub temp_compensated: bool,
}

/// Paket JSON `"type": "snapshot"` yang dikirim langsung oleh firmware ESP32 Modul 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct M1Snapshot {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub cycle: u32,
    pub soil_moisture: M1Moisture,
    pub temperature: M1Temperature,
    pub npk: M1Npk,
    pub ph: M1Ph,
    pub tds_ec: M1TdsEc,
}

/// Fungsi murni: Mengonversi konduktivitas listrik dari µS/cm (output firmware M1) ke mS/cm (kontrak M3).
pub fn ec_us_cm_to_ms_cm(ec_us_cm: f32) -> f32 {
    ec_us_cm / 1000.0
}

/// Fungsi murni: Mengonversi `continuous_index` NPK (`0..=300`) dari firmware M1 menjadi skala `0..=100%`.
pub fn npk_index_to_pct(index: f32) -> f32 {
    (index / 3.0).clamp(0.0, 100.0)
}

impl M1Snapshot {
    /// Fungsi murni: Mengubah paket JSON snapshot ESP32 M1 menjadi [`RawReading`] standar M2.
    ///
    /// Sensor yang berstatus error/timeout/out_of_range (`None`) dipetakan ke nilai sentinel di luar
    /// rentang fisik agar otomatis terdeteksi sebagai `QualityFlag::Bad` dan memicu Buzzer 5V.
    pub fn into_raw_reading(
        &self,
        event_id: &str,
        device_id: &str,
        ts: &str,
        timestamp_sec: u64,
    ) -> RawReading {
        let moisture_raw = if self.soil_moisture.status == "ok" {
            self.soil_moisture.pct.unwrap_or(-1.0)
        } else {
            -1.0
        };
        let temperature_raw = if self.temperature.status == "ok" {
            self.temperature.c.unwrap_or(-999.0)
        } else {
            -999.0
        };
        let npk_raw = if self.npk.status == "ok" {
            self.npk
                .npk_pct
                .or_else(|| self.npk.index.map(npk_index_to_pct))
                .or(self.npk.value)
                .unwrap_or(-1.0)
        } else {
            -1.0
        };
        let ph_raw = if self.ph.status == "ok" {
            self.ph.value.unwrap_or(-1.0)
        } else {
            -1.0
        };
        let ec_raw = if self.tds_ec.status == "ok" {
            self.tds_ec
                .ec_ms_cm
                .or_else(|| self.tds_ec.ec_us_cm.map(ec_us_cm_to_ms_cm))
                .unwrap_or(-1.0)
        } else {
            -1.0
        };

        RawReading {
            event_id: event_id.to_string(),
            device_id: device_id.to_string(),
            ts: ts.to_string(),
            timestamp_sec,
            moisture_raw,
            temperature_raw,
            npk_raw,
            ph_raw,
            ec_raw,
        }
    }
}

/// Fungsi murni: Mem-parsing JSON string snapshot dari firmware ESP32 M1 menjadi [`RawReading`].
pub fn parse_m1_snapshot_json(
    json_str: &str,
    event_id: &str,
    device_id: &str,
    ts: &str,
    timestamp_sec: u64,
) -> Result<RawReading, String> {
    let snap: M1Snapshot =
        serde_json::from_str(json_str).map_err(|e| format!("Gagal parsing JSON M1: {e}"))?;
    if snap.msg_type != "snapshot" {
        return Err(format!(
            "Tipe pesan M1 '{}' bukan 'snapshot'",
            snap.msg_type
        ));
    }
    Ok(snap.into_raw_reading(event_id, device_id, ts, timestamp_sec))
}
