//! Server Utama Terpadu Smart Soil IoT (M1 -> M2 -> M3 -> M4 -> M5 -> M6).
//!
//! Menjalankan:
//! - Web Dashboard Terpadu + Login/Register/RBAC M2 + REST API M3/M4/M5/M6 di `http://localhost:3000`
//! - Endpoint ESP32 Firmware Modul 1 di `POST http://0.0.0.0:8080/api/v1/m2/snapshot`
//! - Tanpa data sensor dummy (menunggu data asli dari ESP32 Modul 1).
//!
//! Jalankan: `cargo run -p soil_server`

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    soil_server::unified_server::run_unified_server().await?;
    Ok(())
}
