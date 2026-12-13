//! Loaders turn a validated manifest into live capabilities.

use std::path::PathBuf;
use std::sync::Arc;

use soil_contracts::{
    Analyzer, ContractError, PluginMeta, Result, RuleEvaluator, CONTRACTS_VERSION,
};

use crate::abi::{major_of, Capability};
use crate::adapter::{DynAnalyzer, DynRuleEvaluator};
use crate::builder::SourceBuilder;
use crate::manifest::ManifestFile;
use crate::native::NativeLibrary;

/// Init and shutdown hooks of a loaded plugin.
pub trait LifecycleHooks: Send + Sync {
    /// Runs once after loading.
    fn init(&self) -> Result<()>;
    /// Runs once before unloading.
    fn shutdown(&self) -> Result<()>;
}

impl LifecycleHooks for NativeLibrary {
    fn init(&self) -> Result<()> {
        NativeLibrary::init(self)
    }

    fn shutdown(&self) -> Result<()> {
        NativeLibrary::shutdown(self)
    }
}

/// Hooks that do nothing, used for statically linked plugins.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoHooks;

impl LifecycleHooks for NoHooks {
    fn init(&self) -> Result<()> {
        Ok(())
    }

    fn shutdown(&self) -> Result<()> {
        Ok(())
    }
}

/// A plugin whose code is in memory but whose init hook has not run yet.
pub struct LoadedPlugin {
    /// Metadata reported by the plugin.
    pub meta: PluginMeta,
    /// Analyzers the plugin provides.
    pub analyzers: Vec<Arc<dyn Analyzer>>,
    /// Rule evaluators the plugin provides.
    pub evaluators: Vec<Arc<dyn RuleEvaluator>>,
    /// Lifecycle hooks.
    pub hooks: Arc<dyn LifecycleHooks>,
    /// Library file, for dynamic plugins.
    pub library_path: Option<PathBuf>,
}

/// Strategy for loading a plugin described by a manifest.
pub trait PluginLoader: Send + Sync {
    /// Loads the plugin code without running its init hook.
    fn load(&self, file: &ManifestFile) -> Result<LoadedPlugin>;
}

/// Loads `cdylib` plugins through the C ABI, optionally building them from source first.
#[derive(Debug, Clone, Default)]
pub struct NativeLoader {
    /// When set, plugins without a prebuilt library are compiled from their `source`.
    pub builder: Option<SourceBuilder>,
}

impl NativeLoader {
    /// Loader that only accepts prebuilt libraries.
    pub fn prebuilt() -> Self {
        Self { builder: None }
    }

    /// Loader that builds missing libraries from source.
    pub fn with_source_builds(builder: SourceBuilder) -> Self {
        Self {
            builder: Some(builder),
        }
    }

    fn library_path(&self, file: &ManifestFile) -> Result<PathBuf> {
        if let Some(path) = file.find_library() {
            return Ok(path);
        }
        match &self.builder {
            Some(builder) => builder.build(file),
            None => Err(ContractError::Plugin(format!(
                "plugin {}: library {} not found and source builds are disabled",
                file.manifest.id,
                file.manifest.library_file_name()
            ))),
        }
    }
}

impl PluginLoader for NativeLoader {
    fn load(&self, file: &ManifestFile) -> Result<LoadedPlugin> {
        let path = self.library_path(file)?;
        let library = Arc::new(NativeLibrary::open(&path)?);
        let descriptor = library.describe()?;
        let manifest = &file.manifest;

        if major_of(&descriptor.contracts_version) != major_of(CONTRACTS_VERSION) {
            return Err(ContractError::Plugin(format!(
                "plugin {} was built with contracts {}, host uses {CONTRACTS_VERSION}",
                manifest.id, descriptor.contracts_version
            )));
        }
        let meta = descriptor.meta;
        if meta.id != manifest.id || meta.version != manifest.version || meta.kind != manifest.kind
        {
            return Err(ContractError::Plugin(format!(
                "library reports {} {} ({:?}) but manifest declares {} {} ({:?})",
                meta.id, meta.version, meta.kind, manifest.id, manifest.version, manifest.kind
            )));
        }
        if descriptor.capability != Capability::for_kind(meta.kind) {
            return Err(ContractError::Plugin(format!(
                "plugin {} of kind {:?} must export {:?}, found {:?}",
                meta.id,
                meta.kind,
                Capability::for_kind(meta.kind),
                descriptor.capability
            )));
        }

        let mut analyzers: Vec<Arc<dyn Analyzer>> = Vec::new();
        let mut evaluators: Vec<Arc<dyn RuleEvaluator>> = Vec::new();
        match descriptor.capability {
            Capability::Analyzer => {
                analyzers.push(Arc::new(DynAnalyzer::new(meta.clone(), library.clone())))
            }
            Capability::RuleEvaluator => evaluators.push(Arc::new(DynRuleEvaluator::new(
                meta.clone(),
                library.clone(),
            ))),
        }

        Ok(LoadedPlugin {
            meta,
            analyzers,
            evaluators,
            hooks: library,
            library_path: Some(path),
        })
    }
}
