//! End-to-end test: builds the demonstration plugins from source (or copies a prebuilt
//! library), loads them at runtime through the C ABI, and drives their lifecycle.

use std::path::{Path, PathBuf};

use chrono::{Duration, Utc};
use m6_plugin::{NativeLoader, PluginManager, PluginState, SourceBuilder};
use soil_contracts::reading::NutrientCategory;
use soil_contracts::{
    AnalysisResult, DeviceId, PlotId, QualityFlag, ReadingWindow, RiskKind, RiskLevel, SoilReading,
};

const PLUGINS: [&str; 3] = ["analytics_threshold", "ai_moisture_forecast", "ec_salinity"];

struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn plugin_sources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins")
}

fn root(tag: &str, edit: impl Fn(&str, String) -> String) -> Root {
    let root = std::env::temp_dir().join(format!("m6-e2e-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for name in PLUGINS {
        let source = plugin_sources().join(name);
        let manifest = std::fs::read_to_string(source.join("plugin.toml")).unwrap();
        let manifest = manifest.replace(
            "source = \".\"",
            &format!("source = {:?}", source.display().to_string()),
        );
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for entry in std::fs::read_dir(&source).unwrap().flatten() {
            if entry.path().extension() == Some(std::env::consts::DLL_EXTENSION.as_ref()) {
                std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
            }
        }
        std::fs::write(dir.join("plugin.toml"), edit(name, manifest)).unwrap();
    }
    Root(root)
}

fn manager(root: &Root) -> PluginManager {
    PluginManager::new(
        &root.0,
        NativeLoader::with_source_builds(SourceBuilder::default()),
    )
    .unwrap()
}

fn wet_window() -> ReadingWindow {
    let plot = PlotId::new();
    let device = DeviceId::new();
    let start = Utc::now() - Duration::minutes(30);
    ReadingWindow {
        plot_id: plot,
        from: start,
        to: Utc::now(),
        readings: (0..30)
            .map(|i| SoilReading {
                device_id: device,
                plot_id: plot,
                ts: start + Duration::minutes(i),
                moisture_pct: 90.0 + (i % 3) as f32 * 0.5,
                temperature_c: 27.0,
                npk_pct: 50.0,
                npk_category: NutrientCategory::Ideal,
                ph: 4.5,
                ec_ms_cm: 0.5,
                quality: QualityFlag::Good,
            })
            .collect(),
    }
}

fn level(analysis: &AnalysisResult, kind: RiskKind) -> RiskLevel {
    analysis
        .risks
        .iter()
        .find(|r| r.kind == kind)
        .map(|r| r.level)
        .unwrap()
}

#[tokio::test]
async fn demo_plugins_load_and_run_dynamically() {
    let root = root("run", |_, m| m);
    let mut manager = manager(&root);
    let report = manager.load_all().unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.loaded.len(), 3);

    let registry = manager.registry();
    assert_eq!(registry.analyzers().len(), 3);
    assert!(registry.evaluators().is_empty());

    let window = wet_window();
    for analyzer in registry.analyzers() {
        let id = analyzer.meta().id;
        let analysis = analyzer.analyze(&window).await.unwrap();
        assert_eq!(analysis.provenance.source, id);
        if id == "ext.ec_salinity" {
            assert_eq!(level(&analysis, RiskKind::EcAnomaly), RiskLevel::Low);
            assert_eq!(level(&analysis, RiskKind::PhShift), RiskLevel::Low);
        } else {
            let wet = level(&analysis, RiskKind::Waterlogging);
            assert!(wet >= RiskLevel::High, "{id}: {wet:?}");
        }
    }
}

#[tokio::test]
async fn lifecycle_controls_work_on_dynamic_plugins() {
    let root = root("lifecycle", |_, m| m);
    let mut manager = manager(&root);
    manager.load_all().unwrap();

    manager.set_enabled("m4.threshold_risk", false).unwrap();
    assert_eq!(manager.registry().analyzers().len(), 2);
    assert_eq!(
        manager.registry().state("m4.threshold_risk").unwrap(),
        PluginState::Disabled
    );

    manager.reload("m6.ai_moisture_forecast").unwrap();
    assert!(manager.registry().contains("m6.ai_moisture_forecast"));

    manager.unload("ext.ec_salinity").unwrap();
    assert_eq!(manager.registry().analyzers().len(), 1);

    let mut restarted = PluginManager::new(&root.0, NativeLoader::prebuilt()).unwrap();
    let report = restarted.load_all().unwrap();
    assert_eq!(report.loaded.len(), 2, "{report:?}");
    assert_eq!(
        restarted.registry().state("m4.threshold_risk").unwrap(),
        PluginState::Disabled
    );
}

#[test]
fn library_that_does_not_match_its_manifest_is_refused() {
    let root = root("mismatch", |name, manifest| {
        if name == "ai_moisture_forecast" {
            manifest.replace("version = \"0.1.0\"", "version = \"9.9.9\"")
        } else {
            manifest
        }
    });
    let mut manager = manager(&root);
    let report = manager.load_all().unwrap();
    let reason = report.failed.get("m6.ai_moisture_forecast").unwrap();
    assert!(reason.contains("manifest declares"), "{reason}");
    let view = manager
        .overview()
        .plugins
        .into_iter()
        .find(|p| p.id == "m6.ai_moisture_forecast")
        .unwrap();
    assert_eq!(view.state, PluginState::Failed);
}
