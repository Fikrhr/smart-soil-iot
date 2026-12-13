//! Standalone plugin management console.
//!
//! Loads every plugin under the plugin directory (building from source when needed) and serves
//! the management page at `http://127.0.0.1:8086/plugins`.
//!
//! ```text
//! cargo run -p m6_plugin --example plugin_console -- [PLUGIN_DIR] [PORT]
//! ```
//!
//! The directory is `PLUGIN_DIR`, else `$M6_PLUGIN_DIR`, else the crate's `plugins` folder. With
//! no database attached, an in-memory store holding one demo plot stands in for stored readings.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use axum::routing::get;
use axum::{Json, Router};
use chrono::{Duration, Utc};
use m6_plugin::{api, NativeLoader, PluginManager, PluginRoot, SourceBuilder};
use soil_contracts::mock::{FakeSensorGenerator, InMemoryReadingStore};
use soil_contracts::{DeviceId, PlotId, ReadingSink};

const DEMO_READINGS: i64 = 6 * 60;

async fn demo_store(plot: PlotId) -> Result<InMemoryReadingStore, soil_contracts::ContractError> {
    let store = InMemoryReadingStore::new();
    let mut generator = FakeSensorGenerator::new(2026);
    let device = DeviceId::new();
    let start = Utc::now() - Duration::minutes(DEMO_READINGS);
    for i in 0..DEMO_READINGS {
        store
            .ingest(generator.reading(device, plot, start + Duration::minutes(i)))
            .await?;
    }
    Ok(store)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let root = PluginRoot::resolve(args.next().map(PathBuf::from));
    let port: u16 = args.next().map(|p| p.parse()).transpose()?.unwrap_or(8086);

    if let Some(reason) = &root.fallback_reason {
        println!("Plugin directory fallback: {reason}");
    }
    println!(
        "Loading plugins from {} ({:?}) ...",
        root.path.display(),
        root.source
    );
    let mut manager = PluginManager::open(
        root,
        NativeLoader::with_source_builds(SourceBuilder::default()),
    )?;
    let report = manager.load_all()?;
    for loaded in &report.loaded {
        println!("  loaded   {loaded}");
    }
    for (id, reason) in &report.failed {
        println!("  failed   {id}: {reason}");
    }

    let plot = PlotId::new();
    let store = Arc::new(demo_store(plot).await?);
    let plots = Json(serde_json::json!([
        { "plot_id": plot, "name": "Demo plot (in-memory store)", "plant": "nanas" }
    ]));

    let app = api::router_with_readings(Arc::new(RwLock::new(manager)), Some(store))
        .merge(Router::new().route("/api/v1/plots", get(move || async move { plots })));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    println!("Demo plot with {DEMO_READINGS} stored readings: {plot}");
    println!("Plugin manager: http://127.0.0.1:{port}/plugins");
    axum::serve(listener, app).await?;
    Ok(())
}
