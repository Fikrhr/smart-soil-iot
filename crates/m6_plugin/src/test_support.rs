//! Helpers shared by unit tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use soil_contracts::{
    AnalysisResult, Analyzer, ContractError, GrowthStage, PlantId, PlotId, Plugin, PluginHost,
    PluginKind, PluginMeta, ReadingWindow, Recommendation, Result, RuleEvaluator,
};

use crate::loader::{LifecycleHooks, LoadedPlugin, PluginLoader};
use crate::manifest::ManifestFile;

/// Temporary directory removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    /// Creates a unique directory under the system temp directory.
    pub fn new(tag: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("m6-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Directory path.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes a file, creating parent directories.
    pub fn write(&self, relative: &str, content: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Empty reading window.
pub fn window() -> ReadingWindow {
    let now = Utc::now();
    ReadingWindow {
        plot_id: PlotId::new(),
        from: now,
        to: now,
        readings: vec![],
    }
}

/// Configurable test plugin.
#[derive(Clone)]
pub struct Dummy {
    id: String,
    version: String,
    major: u32,
    kind: PluginKind,
    failing: bool,
}

impl Dummy {
    /// Analytics plugin.
    pub fn analyzer(id: &str) -> Self {
        Self {
            id: id.into(),
            version: "0.0.1".into(),
            major: 0,
            kind: PluginKind::Analytics,
            failing: false,
        }
    }

    /// Expert rules plugin.
    pub fn evaluator(id: &str) -> Self {
        Self {
            kind: PluginKind::ExpertRules,
            ..Self::analyzer(id)
        }
    }

    /// Overrides the required contracts major.
    pub fn major(mut self, major: u32) -> Self {
        self.major = major;
        self
    }

    /// Makes every call fail.
    pub fn failing(mut self) -> Self {
        self.failing = true;
        self
    }

    fn outcome<T>(&self) -> Result<T> {
        Err(ContractError::Internal(if self.failing {
            "dummy failure".into()
        } else {
            "dummy has no output".into()
        }))
    }
}

#[async_trait]
impl Analyzer for Dummy {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: self.id.clone(),
            name: "dummy".into(),
            version: self.version.clone(),
            kind: self.kind,
            description: String::new(),
            requires_contracts_major: self.major,
        }
    }

    async fn analyze(&self, _window: &ReadingWindow) -> Result<AnalysisResult> {
        self.outcome()
    }
}

#[async_trait]
impl RuleEvaluator for Dummy {
    fn meta(&self) -> PluginMeta {
        Analyzer::meta(self)
    }

    async fn evaluate(
        &self,
        _plant: &PlantId,
        _stage: GrowthStage,
        _analysis: &AnalysisResult,
    ) -> Result<Recommendation> {
        self.outcome()
    }
}

impl Plugin for Dummy {
    fn meta(&self) -> PluginMeta {
        Analyzer::meta(self)
    }

    fn register(&self, host: &mut dyn PluginHost) -> Result<()> {
        if self.kind == PluginKind::Analytics {
            host.register_analyzer(Arc::new(self.clone()));
        } else {
            host.register_rule_evaluator(Arc::new(self.clone()));
        }
        Ok(())
    }
}

#[derive(Default)]
struct FakeState {
    fail_load: Vec<String>,
    fail_init: Vec<String>,
    inits: usize,
    shutdowns: usize,
}

/// Loader that builds in-memory plugins from manifests and counts lifecycle hooks.
#[derive(Clone, Default)]
pub struct FakeLoader(Arc<Mutex<FakeState>>);

impl FakeLoader {
    /// Makes loading the plugin `id` fail.
    pub fn fail_load(&self, id: &str) {
        self.0.lock().unwrap().fail_load.push(id.into());
    }

    /// Makes init fail for any plugin at `version`.
    pub fn fail_init(&self, version: &str) {
        self.0.lock().unwrap().fail_init.push(version.into());
    }

    /// Successful init calls.
    pub fn inits(&self) -> usize {
        self.0.lock().unwrap().inits
    }

    /// Shutdown calls.
    pub fn shutdowns(&self) -> usize {
        self.0.lock().unwrap().shutdowns
    }
}

struct FakeHooks {
    version: String,
    state: Arc<Mutex<FakeState>>,
}

impl LifecycleHooks for FakeHooks {
    fn init(&self) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.fail_init.contains(&self.version) {
            return Err(ContractError::Plugin("init refused".into()));
        }
        state.inits += 1;
        Ok(())
    }

    fn shutdown(&self) -> Result<()> {
        self.state.lock().unwrap().shutdowns += 1;
        Ok(())
    }
}

impl PluginLoader for FakeLoader {
    fn load(&self, file: &ManifestFile) -> Result<LoadedPlugin> {
        let manifest = &file.manifest;
        if self.0.lock().unwrap().fail_load.contains(&manifest.id) {
            return Err(ContractError::Plugin("library missing".into()));
        }
        let dummy = Dummy {
            version: manifest.version.clone(),
            ..Dummy::analyzer(&manifest.id)
        };
        Ok(LoadedPlugin {
            meta: Analyzer::meta(&dummy),
            analyzers: vec![Arc::new(dummy)],
            evaluators: vec![],
            hooks: Arc::new(FakeHooks {
                version: manifest.version.clone(),
                state: self.0.clone(),
            }),
            library_path: None,
        })
    }
}
