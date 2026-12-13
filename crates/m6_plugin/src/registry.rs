//! In-memory registry of installed plugins and the capabilities they serve.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use soil_contracts::{
    Analyzer, ContractError, Plugin, PluginHost, PluginMeta, Result, RuleEvaluator,
};

use crate::adapter::{GuardedAnalyzer, GuardedRuleEvaluator, Health, HealthReport};
use crate::loader::{LifecycleHooks, LoadedPlugin, NoHooks};
use crate::state::PluginState;

/// Consecutive failed calls after which a plugin is reported as [`PluginState::Failed`] and
/// stops being served.
pub const DEFAULT_FAILURE_LIMIT: u32 = 3;

/// Where a plugin's code comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PluginOrigin {
    /// Linked into the host at compile time and installed with [`PluginRegistry::install`].
    Static,
    /// Loaded at runtime from a library.
    Dynamic {
        /// Manifest the plugin was loaded from.
        manifest: PathBuf,
        /// Library file.
        library: Option<PathBuf>,
    },
}

/// Collects the capabilities a [`Plugin`] registers through [`PluginHost`].
#[derive(Default)]
pub struct CapabilityCollector {
    /// Registered analyzers.
    pub analyzers: Vec<Arc<dyn Analyzer>>,
    /// Registered rule evaluators.
    pub evaluators: Vec<Arc<dyn RuleEvaluator>>,
}

impl PluginHost for CapabilityCollector {
    fn register_analyzer(&mut self, analyzer: Arc<dyn Analyzer>) {
        self.analyzers.push(analyzer);
    }

    fn register_rule_evaluator(&mut self, evaluator: Arc<dyn RuleEvaluator>) {
        self.evaluators.push(evaluator);
    }
}

struct Entry {
    meta: PluginMeta,
    state: PluginState,
    origin: PluginOrigin,
    analyzers: Vec<Arc<dyn Analyzer>>,
    evaluators: Vec<Arc<dyn RuleEvaluator>>,
    health: Arc<Health>,
    hooks: Arc<dyn LifecycleHooks>,
}

/// Snapshot of one installed plugin.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PluginInfo {
    /// Plugin metadata.
    pub meta: PluginMeta,
    /// Effective lifecycle state.
    pub state: PluginState,
    /// Where the code comes from.
    pub origin: PluginOrigin,
    /// Number of analyzers provided.
    pub analyzers: usize,
    /// Number of rule evaluators provided.
    pub evaluators: usize,
    /// Call statistics.
    pub health: HealthReport,
}

/// A plugin taken out of the registry; its shutdown hook has not run yet.
pub struct RemovedPlugin {
    /// Metadata of the removed plugin.
    pub meta: PluginMeta,
    /// Hooks to call for shutdown.
    pub hooks: Arc<dyn LifecycleHooks>,
}

/// Registry of installed plugins keyed by id.
pub struct PluginRegistry {
    entries: BTreeMap<String, Entry>,
    failure_limit: u32,
}

impl Default for PluginRegistry {
    fn default() -> Self {
        Self::with_failure_limit(DEFAULT_FAILURE_LIMIT)
    }
}

impl PluginRegistry {
    /// Empty registry with [`DEFAULT_FAILURE_LIMIT`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Empty registry that fails a plugin after `limit` consecutive failed calls.
    pub fn with_failure_limit(limit: u32) -> Self {
        Self {
            entries: BTreeMap::new(),
            failure_limit: limit.max(1),
        }
    }

    /// Installs a statically linked plugin: checks compatibility and duplicates, lets the plugin
    /// register its capabilities, and enables it.
    pub fn install(&mut self, plugin: &dyn Plugin) -> Result<()> {
        let meta = plugin.meta();
        check_compatible(&meta)?;
        self.check_free(&meta.id)?;
        let mut collector = CapabilityCollector::default();
        plugin.register(&mut collector)?;
        self.insert(
            meta,
            collector.analyzers,
            collector.evaluators,
            Arc::new(NoHooks),
            PluginOrigin::Static,
            true,
        );
        Ok(())
    }

    /// Installs a plugin whose init hook already succeeded.
    pub fn install_loaded(
        &mut self,
        loaded: LoadedPlugin,
        origin: PluginOrigin,
        enabled: bool,
    ) -> Result<()> {
        check_compatible(&loaded.meta)?;
        self.check_free(&loaded.meta.id)?;
        self.insert(
            loaded.meta,
            loaded.analyzers,
            loaded.evaluators,
            loaded.hooks,
            origin,
            enabled,
        );
        Ok(())
    }

    fn check_free(&self, id: &str) -> Result<()> {
        if self.entries.contains_key(id) {
            return Err(ContractError::Plugin(format!(
                "plugin {id} is already installed"
            )));
        }
        Ok(())
    }

    fn insert(
        &mut self,
        meta: PluginMeta,
        analyzers: Vec<Arc<dyn Analyzer>>,
        evaluators: Vec<Arc<dyn RuleEvaluator>>,
        hooks: Arc<dyn LifecycleHooks>,
        origin: PluginOrigin,
        enabled: bool,
    ) {
        let health = Arc::new(Health::default());
        let analyzers = analyzers
            .into_iter()
            .map(|a| Arc::new(GuardedAnalyzer::new(a, health.clone())) as Arc<dyn Analyzer>)
            .collect();
        let evaluators = evaluators
            .into_iter()
            .map(|e| {
                Arc::new(GuardedRuleEvaluator::new(e, health.clone())) as Arc<dyn RuleEvaluator>
            })
            .collect();
        let state = if enabled {
            PluginState::Enabled
        } else {
            PluginState::Disabled
        };
        self.entries.insert(
            meta.id.clone(),
            Entry {
                meta,
                state,
                origin,
                analyzers,
                evaluators,
                health,
                hooks,
            },
        );
    }

    /// Removes a plugin so it can be shut down.
    pub fn remove(&mut self, id: &str) -> Result<RemovedPlugin> {
        let entry = self
            .entries
            .remove(id)
            .ok_or_else(|| ContractError::NotFound(format!("plugin {id}")))?;
        Ok(RemovedPlugin {
            meta: entry.meta,
            hooks: entry.hooks,
        })
    }

    /// Whether a plugin with this id is installed.
    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    /// Metadata of an installed plugin.
    pub fn meta(&self, id: &str) -> Option<&PluginMeta> {
        self.entries.get(id).map(|e| &e.meta)
    }

    /// Installed plugins sorted by id, each with whether it is currently served.
    pub fn list(&self) -> Vec<(&PluginMeta, bool)> {
        self.entries
            .values()
            .map(|e| (&e.meta, self.effective(e).is_active()))
            .collect()
    }

    /// Enables or disables a plugin. Enabling a failed plugin resets its failure counter.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        let limit = self.failure_limit;
        let entry = self
            .entries
            .get_mut(id)
            .ok_or_else(|| ContractError::NotFound(format!("plugin {id}")))?;
        let current = effective_state(entry, limit);
        let next = if enabled {
            PluginState::Enabled
        } else {
            PluginState::Disabled
        };
        if current != next {
            current.transition(next)?;
        }
        entry.health.reset();
        entry.state = next;
        Ok(())
    }

    /// Effective lifecycle state of a plugin.
    pub fn state(&self, id: &str) -> Result<PluginState> {
        self.entries
            .get(id)
            .map(|e| self.effective(e))
            .ok_or_else(|| ContractError::NotFound(format!("plugin {id}")))
    }

    /// Snapshots of all installed plugins, sorted by id.
    pub fn infos(&self) -> Vec<PluginInfo> {
        self.entries
            .values()
            .map(|e| PluginInfo {
                meta: e.meta.clone(),
                state: self.effective(e),
                origin: e.origin.clone(),
                analyzers: e.analyzers.len(),
                evaluators: e.evaluators.len(),
                health: e.health.report(),
            })
            .collect()
    }

    /// Analyzers of enabled, healthy plugins.
    pub fn analyzers(&self) -> Vec<Arc<dyn Analyzer>> {
        self.active()
            .flat_map(|e| e.analyzers.iter().cloned())
            .collect()
    }

    /// Rule evaluators of enabled, healthy plugins.
    pub fn evaluators(&self) -> Vec<Arc<dyn RuleEvaluator>> {
        self.active()
            .flat_map(|e| e.evaluators.iter().cloned())
            .collect()
    }

    fn active(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .values()
            .filter(|e| self.effective(e).is_active())
    }

    fn effective(&self, entry: &Entry) -> PluginState {
        effective_state(entry, self.failure_limit)
    }
}

fn effective_state(entry: &Entry, limit: u32) -> PluginState {
    if entry.state == PluginState::Enabled && entry.health.consecutive_failures() >= limit {
        PluginState::Failed
    } else {
        entry.state
    }
}

fn check_compatible(meta: &PluginMeta) -> Result<()> {
    if meta.is_compatible() {
        Ok(())
    } else {
        Err(ContractError::Plugin(format!(
            "plugin {} requires contracts major {}, incompatible with {}",
            meta.id,
            meta.requires_contracts_major,
            soil_contracts::CONTRACTS_VERSION
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{window, Dummy};

    #[test]
    fn install_registers_analyzer() {
        let mut reg = PluginRegistry::new();
        reg.install(&Dummy::analyzer("t.a")).unwrap();
        assert_eq!(reg.analyzers().len(), 1);
        assert_eq!(reg.list().len(), 1);
        assert_eq!(reg.state("t.a").unwrap(), PluginState::Enabled);
    }

    #[test]
    fn incompatible_plugin_is_rejected() {
        let mut reg = PluginRegistry::new();
        let err = reg.install(&Dummy::analyzer("t.a").major(99)).unwrap_err();
        assert!(matches!(err, ContractError::Plugin(_)));
        assert!(reg.analyzers().is_empty());
    }

    #[test]
    fn duplicate_plugin_is_rejected() {
        let mut reg = PluginRegistry::new();
        reg.install(&Dummy::analyzer("t.a")).unwrap();
        assert!(reg.install(&Dummy::analyzer("t.a")).is_err());
    }

    #[test]
    fn disabled_plugin_is_hidden() {
        let mut reg = PluginRegistry::new();
        reg.install(&Dummy::analyzer("t.a")).unwrap();
        reg.install(&Dummy::evaluator("t.e")).unwrap();
        reg.set_enabled("t.a", false).unwrap();
        assert!(reg.analyzers().is_empty());
        assert_eq!(reg.evaluators().len(), 1);
        reg.set_enabled("t.a", true).unwrap();
        assert_eq!(reg.analyzers().len(), 1);
        assert!(reg.set_enabled("missing", true).is_err());
    }

    #[tokio::test]
    async fn repeated_failures_fail_the_plugin_until_re_enabled() {
        let mut reg = PluginRegistry::with_failure_limit(2);
        reg.install(&Dummy::analyzer("t.a").failing()).unwrap();
        let analyzer = reg.analyzers().remove(0);
        for _ in 0..2 {
            assert!(analyzer.analyze(&window()).await.is_err());
        }
        assert_eq!(reg.state("t.a").unwrap(), PluginState::Failed);
        assert!(reg.analyzers().is_empty());
        assert_eq!(reg.infos()[0].health.failures, 2);

        reg.set_enabled("t.a", true).unwrap();
        assert_eq!(reg.state("t.a").unwrap(), PluginState::Enabled);
        assert_eq!(reg.analyzers().len(), 1);
    }

    #[test]
    fn remove_returns_hooks() {
        let mut reg = PluginRegistry::new();
        reg.install(&Dummy::analyzer("t.a")).unwrap();
        let removed = reg.remove("t.a").unwrap();
        assert_eq!(removed.meta.id, "t.a");
        removed.hooks.shutdown().unwrap();
        assert!(!reg.contains("t.a"));
        assert!(reg.remove("t.a").is_err());
    }
}
