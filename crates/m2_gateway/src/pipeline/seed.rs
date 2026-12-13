// ============================================================================
// FILE: src/pipeline/seed.rs
// STATUS: IMMUTABLE INITIAL CONFIGURATION — Akun RBAC & Perangkat Modul 1 (Tanpa Data Sensor Dummy)
// ============================================================================

use super::GatewaySnapshot;
use crate::contracts::PlotMeta;
use crate::device::{Device, Registry};
use crate::rbac::Role;
use crate::user::{sinkron_perangkat_user_murni, Kepemilikan, User};
use std::collections::{HashMap, HashSet};

impl GatewaySnapshot {
    /// Fungsi murni: Membuat state awal sistem tanpa data sensor dummy.
    /// Hanya mendaftarkan perangkat fisik Modul 1 (`esp32-gambut-01`) dan akun pengguna RBAC.
    pub fn initial_seed() -> Self {
        let dev1 = Device::provision(
            "esp32-gambut-01",
            "Node Sensor ESP32 Gambut (Modul 1)",
            "ESP32 + SEN0308 Moisture + DS18B20 + NPK UART2 + pH DMS + SEN0244 TDS/EC",
            10,
        )
        .unwrap_or_else(|_| Device::new("esp32-gambut-01", "Node ESP32 Modul 1", "ESP32"));

        let registry = Registry::new().registrasi_murni(dev1).unwrap_or_default();

        let plot1 = PlotMeta {
            plot_id: "PLOT-KALTENG-01".to_string(),
            name: "Petak Lahan Gambut Modul 1".to_string(),
            latitude: -2.2083,
            longitude: 113.9167,
            area_ha: 1.5,
            plant: "nanas".to_string(),
        };

        let kepemilikan =
            Kepemilikan::new().tetapkan_lengkap_murni("esp32-gambut-01", "petani_budi", plot1);

        let base_users = vec![
            User::new("admin_utama", Role::Admin).with_password("admin123"),
            User::new("petani_budi", Role::Operator).with_password("budi123"),
            User::new("petani_siti", Role::Operator).with_password("siti123"),
            User::new("peneliti_rina", Role::Viewer).with_password("rina123"),
        ];
        let users = sinkron_perangkat_user_murni(&base_users, &kepemilikan);

        Self {
            registry,
            kepemilikan,
            users,
            network_online: true,
            offline_buffer: Vec::new(),
            processed_events: HashSet::new(),
            last_sampling_time: HashMap::new(),
            m3_sink_records: Vec::new(),
        }
    }
}
