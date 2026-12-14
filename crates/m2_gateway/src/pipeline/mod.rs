// ============================================================================
// FILE: src/pipeline/mod.rs
// STATUS: 100% PURE FUNCTION COMPOSITION & IMMUTABLE STATE MACHINE (Jantung Gateway Modul 2)
// ============================================================================

mod seed;
#[cfg(test)]
mod tests;

use crate::anomaly::{
    check_anomaly, check_interval, should_trigger_buzzer, validate_and_transform,
};
use crate::contracts::{parse_m1_snapshot_json, M3IngestEnvelope, PlotMeta, RawReading};
use crate::device::{Device, Registry};
use crate::retry::{enqueue_after_retry_exhausted, take_reconnect_batch, BufferedItem};
use crate::user::{Kepemilikan, User};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewaySnapshot {
    pub registry: Registry,
    pub kepemilikan: Kepemilikan,
    pub users: Vec<User>,
    pub network_online: bool,
    pub offline_buffer: Vec<BufferedItem>,
    pub processed_events: HashSet<String>,
    pub last_sampling_time: HashMap<String, u64>,
    pub m3_sink_records: Vec<M3IngestEnvelope>,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PipelineOutcome {
    ForwardedToM3 {
        envelope: M3IngestEnvelope,
        message: String,
    },
    BufferedOffline {
        buffered_count: usize,
        message: String,
    },
    Rejected {
        code: u16,
        reason: String,
    },
}

/// Fungsi murni utama (default protokol HTTP).
pub fn process_sensor_event_pure(
    snapshot: &GatewaySnapshot,
    raw: RawReading,
) -> (GatewaySnapshot, PipelineOutcome) {
    process_sensor_event_with_protocol_pure(snapshot, raw, "HTTP")
}

/// Fungsi murni: Menerima JSON snapshot langsung dari firmware ESP32 Modul 1,
/// mengonversinya (termasuk EC µS/cm -> mS/cm dan NPK 0..300 -> 0..100%),
/// lalu menjalankan pipa pemrosesan Modul 2 secara imutabel.
pub fn process_m1_snapshot_pure(
    snapshot: &GatewaySnapshot,
    m1_json: &str,
    event_id: &str,
    device_id: &str,
    ts: &str,
    timestamp_sec: u64,
    protocol: &str,
) -> (GatewaySnapshot, PipelineOutcome) {
    match parse_m1_snapshot_json(m1_json, event_id, device_id, ts, timestamp_sec) {
        Ok(raw) => process_sensor_event_with_protocol_pure(snapshot, raw, protocol),
        Err(reason) => (
            snapshot.clone(),
            PipelineOutcome::Rejected { code: 400, reason },
        ),
    }
}

/// Langkah 1 (Fungsi Murni): Menyimpan data ke Offline Buffer secara imutabel jika jaringan mati.
pub fn tangani_jaringan_offline(
    snapshot: &GatewaySnapshot,
    raw: &RawReading,
    protocol: &str,
) -> (GatewaySnapshot, PipelineOutcome) {
    let next_buffer =
        enqueue_after_retry_exhausted(&snapshot.offline_buffer, raw.clone(), protocol, 3, 500);
    let buffered_count = next_buffer.len();
    let next_snapshot = GatewaySnapshot {
        offline_buffer: next_buffer,
        ..snapshot.clone()
    };
    let message = format!(
        "[{protocol}] Jaringan OFFLINE: Retry 3x (500ms, 1000ms, 2000ms) gagal -> Event '{}' dari '{}' disimpan ke Offline Buffer (Total antrean: {buffered_count})",
        raw.event_id, raw.device_id
    );
    (
        next_snapshot,
        PipelineOutcome::BufferedOffline {
            buffered_count,
            message,
        },
    )
}

/// Langkah 2 (Fungsi Murni): Memastikan event_id belum pernah diproses sebelumnya (Idempotency).
#[allow(clippy::result_large_err)]
pub fn validasi_duplikasi_event(
    processed_events: &HashSet<String>,
    event_id: &str,
) -> Result<(), PipelineOutcome> {
    if processed_events.contains(event_id) {
        return Err(PipelineOutcome::Rejected {
            code: 409,
            reason: format!("Event '{event_id}' sudah pernah diproses sebelumnya"),
        });
    }
    Ok(())
}

/// Langkah 3 (Fungsi Murni): Memastikan perangkat terdaftar di Registry Modul 2.
#[allow(clippy::result_large_err)]
pub fn validasi_perangkat_terdaftar<'a>(
    registry: &'a Registry,
    device_id: &str,
) -> Result<&'a Device, PipelineOutcome> {
    registry
        .cari(device_id)
        .ok_or_else(|| PipelineOutcome::Rejected {
            code: 401,
            reason: format!("Perangkat '{device_id}' tidak terdaftar di Registry Modul 2"),
        })
}

/// Langkah 4 (Fungsi Murni): Memastikan perangkat sudah dipetakan ke pemilik dan PlotMeta Modul 3.
#[allow(clippy::result_large_err)]
pub fn validasi_pemetaan_kepemilikan(
    kepemilikan: &Kepemilikan,
    device_id: &str,
) -> Result<(String, PlotMeta), PipelineOutcome> {
    match (
        kepemilikan.pemilik(device_id),
        kepemilikan.plot_of(device_id),
    ) {
        (Some(owner), Some(plot_meta)) => Ok((owner.clone(), plot_meta.clone())),
        _ => Err(PipelineOutcome::Rejected {
            code: 403,
            reason: format!("Perangkat '{device_id}' belum dipetakan ke pemilik atau PlotMeta"),
        }),
    }
}

/// Langkah 5 (Fungsi Murni): Memeriksa apakah pengiriman data mematuhi interval sampling perangkat.
#[allow(clippy::result_large_err)]
pub fn validasi_interval_sampling(
    last_sampling_time: &HashMap<String, u64>,
    device_id: &str,
    current_timestamp_sec: u64,
    sampling_interval_sec: u64,
) -> Result<(), PipelineOutcome> {
    let Some(&last_ts) = last_sampling_time.get(device_id) else {
        return Ok(());
    };
    if check_interval(current_timestamp_sec, last_ts, sampling_interval_sec) {
        return Ok(());
    }
    let selisih = current_timestamp_sec.saturating_sub(last_ts);
    Err(PipelineOutcome::Rejected {
        code: 429,
        reason: format!(
            "Sampling terlalu cepat ({selisih}s < interval {sampling_interval_sec}s). Menghemat baterai 18650 & kuota SIM7000E."
        ),
    })
}

/// Langkah 6 (Fungsi Murni): Validasi rentang fisik, transformasi SoilReading, dan deteksi anomali edge.
#[allow(clippy::result_large_err)]
pub fn bangun_envelope_m3(
    raw: &RawReading,
    plot_meta: PlotMeta,
    owner_username: String,
) -> Result<M3IngestEnvelope, PipelineOutcome> {
    let reading = validate_and_transform(raw, &plot_meta)
        .map_err(|reason| PipelineOutcome::Rejected { code: 400, reason })?;
    let anomalies = check_anomaly(raw);
    let buzzer_alarm_active = should_trigger_buzzer(reading.quality);

    Ok(M3IngestEnvelope {
        reading,
        plot_meta,
        owner_username,
        anomalies,
        buzzer_alarm_active,
    })
}

/// Langkah 7 (Fungsi Murni): Membangun GatewaySnapshot baru secara imutabel setelah validasi sukses.
pub fn perbarui_snapshot_sukses(
    snapshot: &GatewaySnapshot,
    raw: &RawReading,
    envelope: &M3IngestEnvelope,
) -> GatewaySnapshot {
    let next_events: HashSet<String> = snapshot
        .processed_events
        .iter()
        .cloned()
        .chain(std::iter::once(raw.event_id.clone()))
        .collect();

    let next_last_time: HashMap<String, u64> = snapshot
        .last_sampling_time
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .chain(std::iter::once((raw.device_id.clone(), raw.timestamp_sec)))
        .collect();

    let next_m3_records: Vec<M3IngestEnvelope> = snapshot
        .m3_sink_records
        .iter()
        .cloned()
        .chain(std::iter::once(envelope.clone()))
        .collect();

    GatewaySnapshot {
        processed_events: next_events,
        last_sampling_time: next_last_time,
        m3_sink_records: next_m3_records,
        ..snapshot.clone()
    }
}

/// Fungsi murni pembentuk pesan status pengiriman ke Modul 3.
fn format_pesan_sukses(protocol: &str, envelope: &M3IngestEnvelope) -> String {
    if envelope.buzzer_alarm_active {
        return format!(
            "[{protocol}] Diterima dengan ALARM BUZZER AKTIF (Quality: {:?}) -> Diteruskan ke ReadingSink M3",
            envelope.reading.quality
        );
    }
    format!(
        "[{protocol}] Validasi sukses (Quality: {:?}) -> SoilReading & PlotMeta diteruskan ke ReadingSink M3",
        envelope.reading.quality
    )
}

/// Jantung pipa pemrosesan murni Modul 2 (mendukung HTTP & MQTT).
pub fn process_sensor_event_with_protocol_pure(
    snapshot: &GatewaySnapshot,
    raw: RawReading,
    protocol: &str,
) -> (GatewaySnapshot, PipelineOutcome) {
    // 1. Cek jika jaringan sedang Offline -> retry habis -> simpan ke Offline Buffer (Immutable)
    if !snapshot.network_online {
        return tangani_jaringan_offline(snapshot, &raw, protocol);
    }

    // 2. Cek duplikasi event_id (Idempotency)
    if let Err(rejected) = validasi_duplikasi_event(&snapshot.processed_events, &raw.event_id) {
        return (snapshot.clone(), rejected);
    }

    // 3. Cek apakah perangkat terdaftar di Registry (Device Identification)
    let device = match validasi_perangkat_terdaftar(&snapshot.registry, &raw.device_id) {
        Ok(d) => d,
        Err(rejected) => return (snapshot.clone(), rejected),
    };

    // 4. Cek pemetaan pemilik & PlotMeta untuk kontrak Modul 3
    let (owner, plot_meta) =
        match validasi_pemetaan_kepemilikan(&snapshot.kepemilikan, &raw.device_id) {
            Ok(mapped) => mapped,
            Err(rejected) => return (snapshot.clone(), rejected),
        };

    // 5. Cek Interval Sampling (Sampling Interval Control)
    if let Err(rejected) = validasi_interval_sampling(
        &snapshot.last_sampling_time,
        &raw.device_id,
        raw.timestamp_sec,
        device.sampling_interval_sec,
    ) {
        return (snapshot.clone(), rejected);
    }

    // 6. Validasi & Transformasi Fungsional (RawReading -> SoilReading) + Deteksi Anomali Edge
    let envelope = match bangun_envelope_m3(&raw, plot_meta, owner) {
        Ok(env) => env,
        Err(rejected) => return (snapshot.clone(), rejected),
    };

    // 7. Bangun Snapshot Baru secara Immutable (Tanpa memutasi snapshot lama)
    let next_snapshot = perbarui_snapshot_sukses(snapshot, &raw, &envelope);
    let message = format_pesan_sukses(protocol, &envelope);

    (
        next_snapshot,
        PipelineOutcome::ForwardedToM3 { envelope, message },
    )
}

/// Fungsi akumulator murni untuk satu item saat Upload-on-Reconnect.
fn proses_item_reconnect(
    state: (GatewaySnapshot, Vec<PipelineOutcome>),
    item: BufferedItem,
) -> (GatewaySnapshot, Vec<PipelineOutcome>) {
    let (current_snap, outcomes) = state;
    let (next_snap, outcome) = process_sensor_event_pure(&current_snap, item.raw);
    let next_outcomes = outcomes
        .into_iter()
        .chain(std::iter::once(outcome))
        .collect();
    (next_snap, next_outcomes)
}

/// Upload-on-Reconnect murni menggunakan Higher-Order Function `.fold()`.
pub fn flush_offline_buffer_pure(
    snapshot: &GatewaySnapshot,
) -> (GatewaySnapshot, Vec<PipelineOutcome>) {
    let online_snapshot = GatewaySnapshot {
        network_online: true,
        offline_buffer: Vec::new(),
        ..snapshot.clone()
    };

    let (batch_to_send, _) =
        take_reconnect_batch(&snapshot.offline_buffer, snapshot.offline_buffer.len());

    batch_to_send
        .into_iter()
        .fold((online_snapshot, Vec::new()), proses_item_reconnect)
}
