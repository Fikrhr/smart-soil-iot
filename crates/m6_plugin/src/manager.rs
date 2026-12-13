//! Lifecycle management of dynamic plugins in a plugin root directory.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use soil_contracts::{ContractError, PluginKind, Result};

use crate::adapter::HealthReport;
use crate::discovery::{discover, Discovery, Rejection};
use crate::loader::PluginLoader;
use crate::registry::{PluginOrigin, PluginRegistry};
use crate::root::{PluginRoot, RootSource};
use crate::state::PluginState;
use crate::version::Version;

/// File in the plugin root that persists user choices across restarts.
pub const SETTINGS_FILE: &str = ".m6-settings.toml";

/// User choices that survive a restart.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Plugins the user disabled.
    pub disabled: BTreeSet<String>,
    /// Plugins the user unloaded; they are skipped by [`PluginManager::load_all`].
    pub unloaded: BTreeSet<String>,
    /// Versions the user activated explicitly; otherwise the latest version is used.
    pub pinned: BTreeMap<String, Version>,
}

impl Settings {
    fn read(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|error| {
                ContractError::Storage(format!("invalid {}: {error}", path.display()))
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(ContractError::Storage(format!(
                "cannot read {}: {error}",
                path.display()
            ))),
        }
    }

    fn write(&self, path: &Path) -> Result<()> {
        let text = toml::to_string(self)
            .map_err(|error| ContractError::Internal(format!("cannot encode settings: {error}")))?;
        std::fs::write(path, text).map_err(|error| {
            ContractError::Storage(format!("cannot write {}: {error}", path.display()))
        })
    }
}

/// Outcome of [`PluginManager::load_all`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LoadReport {
    /// Plugins loaded by this call, as `id@version`.
    pub loaded: Vec<String>,
    /// Plugins that failed to load, with the reason.
    pub failed: BTreeMap<String, String>,
    /// Manifests rejected during discovery.
    pub rejected: usize,
}

/// One row of the management interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PluginView {
    /// Plugin id.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Category.
    pub kind: PluginKind,
    /// Lifecycle state.
    pub state: PluginState,
    /// Version currently loaded.
    pub active_version: Option<String>,
    /// Versions found on disk, ascending.
    pub available_versions: Vec<String>,
    /// Version the user pinned.
    pub pinned_version: Option<String>,
    /// Whether the plugin was linked statically or loaded at runtime.
    pub origin: Option<PluginOrigin>,
    /// Call statistics.
    pub health: HealthReport,
    /// Last load or lifecycle error.
    pub error: Option<String>,
}

/// Everything the management interface shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Overview {
    /// Plugin root directory.
    pub root: PathBuf,
    /// Setting that chose the root, when the manager was opened from a [`PluginRoot`].
    pub root_source: Option<RootSource>,
    /// Why a configured root was replaced by the default, if it was.
    pub root_fallback: Option<String>,
    /// Known plugins, sorted by id.
    pub plugins: Vec<PluginView>,
    /// Rejected manifests.
    pub rejected: Vec<Rejection>,
}

/// Discovers, loads, upgrades, rolls back and unloads dynamic plugins.
///
/// Statically linked plugins can still be installed through [`PluginManager::registry_mut`];
/// they are listed alongside dynamic ones.
pub struct PluginManager {
    root: PathBuf,
    root_info: Option<PluginRoot>,
    loader: Box<dyn PluginLoader>,
    registry: PluginRegistry,
    discovery: Discovery,
    settings: Settings,
    errors: BTreeMap<String, String>,
}

impl PluginManager {
    /// Manager for `root`, reading persisted settings if present. Nothing is loaded yet.
    pub fn new(root: impl Into<PathBuf>, loader: impl PluginLoader + 'static) -> Result<Self> {
        let root = root.into();
        let settings = Settings::read(&root.join(SETTINGS_FILE))?;
        Ok(Self {
            root,
            root_info: None,
            loader: Box::new(loader),
            registry: PluginRegistry::new(),
            discovery: Discovery::default(),
            settings,
            errors: BTreeMap::new(),
        })
    }

    /// Manager for a resolved [`PluginRoot`]; the overview reports where the root came from.
    pub fn open(root: PluginRoot, loader: impl PluginLoader + 'static) -> Result<Self> {
        let mut manager = Self::new(root.path.clone(), loader)?;
        manager.root_info = Some(root);
        Ok(manager)
    }

    /// Plugin root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Installed plugins and their capabilities.
    pub fn registry(&self) -> &PluginRegistry {
        &self.registry
    }

    /// Mutable access, for installing statically linked plugins.
    pub fn registry_mut(&mut self) -> &mut PluginRegistry {
        &mut self.registry
    }

    /// Persisted user choices.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Rescans the plugin root.
    pub fn scan(&mut self) -> Result<&Discovery> {
        self.discovery = discover(&self.root)?;
        Ok(&self.discovery)
    }

    /// Rescans and loads every discovered plugin that is not loaded or unloaded by the user.
    /// Failures are reported, not returned as errors.
    pub fn load_all(&mut self) -> Result<LoadReport> {
        self.scan()?;
        let mut report = LoadReport {
            rejected: self.discovery.rejected.len(),
            ..LoadReport::default()
        };
        let ids: Vec<String> = self.discovery.plugins.keys().cloned().collect();
        for id in ids {
            if self.registry.contains(&id) || self.settings.unloaded.contains(&id) {
                continue;
            }
            match self.target_version(&id).and_then(|v| self.activate(&id, v)) {
                Ok(version) => report.loaded.push(format!("{id}@{version}")),
                Err(error) => {
                    report.failed.insert(id, error.to_string());
                }
            }
        }
        Ok(report)
    }

    /// Loads one plugin at its pinned or latest version, clearing a previous unload.
    pub fn load(&mut self, id: &str) -> Result<Version> {
        self.scan()?;
        let version = self.target_version(id)?;
        let version = self.activate(id, version)?;
        self.update_settings(|s| {
            s.unloaded.remove(id);
        })?;
        Ok(version)
    }

    /// Shuts a plugin down and removes it. It stays unloaded until [`PluginManager::load`].
    pub fn unload(&mut self, id: &str) -> Result<()> {
        self.update_settings(|s| {
            s.unloaded.insert(id.to_string());
        })?;
        self.shutdown(id)
    }

    /// Rescans, then unloads and loads the plugin again, picking up a rebuilt library.
    pub fn reload(&mut self, id: &str) -> Result<Version> {
        self.scan()?;
        let version = self.target_version(id)?;
        if self.registry.contains(id) {
            self.shutdown(id)?;
        }
        self.activate(id, version)
    }

    /// Switches a plugin to `version` and pins it. The new version is loaded and initialised
    /// before the old one is shut down, so a failed upgrade leaves the old version running.
    pub fn upgrade(&mut self, id: &str, version: Version) -> Result<()> {
        self.scan()?;
        self.activate(id, version)?;
        self.update_settings(|s| {
            s.pinned.insert(id.to_string(), version);
            s.unloaded.remove(id);
        })
    }

    /// Switches a plugin to the highest available version below the active one.
    pub fn rollback(&mut self, id: &str) -> Result<Version> {
        self.scan()?;
        let current = self.active_version(id).ok_or_else(|| {
            ContractError::Plugin(format!("plugin {id} is not loaded from a manifest"))
        })?;
        let previous = self
            .discovery
            .versions(id)
            .into_iter()
            .filter(|v| *v < current)
            .max()
            .ok_or_else(|| {
                ContractError::Plugin(format!("plugin {id} has no version older than {current}"))
            })?;
        self.upgrade(id, previous)?;
        Ok(previous)
    }

    /// Enables or disables a plugin and remembers the choice.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        self.registry.state(id)?;
        self.update_settings(|s| {
            if enabled {
                s.disabled.remove(id);
            } else {
                s.disabled.insert(id.to_string());
            }
        })?;
        self.registry.set_enabled(id, enabled)
    }

    /// Data for the management interface.
    pub fn overview(&self) -> Overview {
        let mut views: BTreeMap<String, PluginView> = BTreeMap::new();

        for (id, versions) in &self.discovery.plugins {
            let Some((_, latest)) = versions.last() else {
                continue;
            };
            let manifest = &latest.manifest;
            let state = if self.errors.contains_key(id) {
                PluginState::Failed
            } else if self.settings.unloaded.contains(id) {
                PluginState::Unloaded
            } else {
                PluginState::Validated
            };
            views.insert(
                id.clone(),
                PluginView {
                    id: id.clone(),
                    name: manifest.name.clone(),
                    description: manifest.description.clone(),
                    kind: manifest.kind,
                    state,
                    active_version: None,
                    available_versions: versions.iter().map(|(v, _)| v.to_string()).collect(),
                    pinned_version: self.settings.pinned.get(id).map(Version::to_string),
                    origin: None,
                    health: HealthReport::default(),
                    error: self.errors.get(id).cloned(),
                },
            );
        }

        for info in self.registry.infos() {
            let id = info.meta.id.clone();
            let view = views.entry(id.clone()).or_insert_with(|| PluginView {
                id: id.clone(),
                name: String::new(),
                description: String::new(),
                kind: info.meta.kind,
                state: info.state,
                active_version: None,
                available_versions: vec![],
                pinned_version: None,
                origin: None,
                health: HealthReport::default(),
                error: self.errors.get(&id).cloned(),
            });
            view.name = info.meta.name.clone();
            view.description = info.meta.description.clone();
            view.kind = info.meta.kind;
            view.state = info.state;
            view.active_version = Some(info.meta.version.clone());
            view.origin = Some(info.origin.clone());
            view.health = info.health.clone();
        }

        Overview {
            root: self.root.clone(),
            root_source: self.root_info.as_ref().map(|r| r.source),
            root_fallback: self
                .root_info
                .as_ref()
                .and_then(|r| r.fallback_reason.clone()),
            plugins: views.into_values().collect(),
            rejected: self.discovery.rejected.clone(),
        }
    }

    fn target_version(&self, id: &str) -> Result<Version> {
        if let Some(pinned) = self.settings.pinned.get(id) {
            if self.discovery.find(id, *pinned).is_some() {
                return Ok(*pinned);
            }
        }
        self.discovery.latest(id).map(|(v, _)| *v).ok_or_else(|| {
            ContractError::NotFound(format!("plugin {id} in {}", self.root.display()))
        })
    }

    fn active_version(&self, id: &str) -> Option<Version> {
        self.registry.meta(id)?.version.parse().ok()
    }

    fn activate(&mut self, id: &str, version: Version) -> Result<Version> {
        let file = self
            .discovery
            .find(id, version)
            .cloned()
            .ok_or_else(|| ContractError::NotFound(format!("plugin {id} version {version}")))?;

        let mut state = PluginState::Discovered.transition(PluginState::Validated)?;
        let result = self.loader.load(&file).and_then(|loaded| {
            state = state.transition(PluginState::Loaded)?;
            loaded.hooks.init()?;
            state = state.transition(PluginState::Ready)?;
            Ok(loaded)
        });
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(error) => {
                self.errors
                    .insert(id.to_string(), format!("{state:?} -> Failed: {error}"));
                return Err(error);
            }
        };

        if self.registry.contains(id) {
            self.shutdown(id)?;
        }
        let origin = PluginOrigin::Dynamic {
            manifest: file.path(),
            library: loaded.library_path.clone(),
        };
        let enabled = !self.settings.disabled.contains(id);
        self.registry.install_loaded(loaded, origin, enabled)?;
        self.errors.remove(id);
        Ok(version)
    }

    fn shutdown(&mut self, id: &str) -> Result<()> {
        let removed = self.registry.remove(id)?;
        if let Err(error) = removed.hooks.shutdown() {
            self.errors
                .insert(id.to_string(), format!("shutdown failed: {error}"));
        }
        Ok(())
    }

    fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut next = self.settings.clone();
        change(&mut next);
        if next != self.settings {
            next.write(&self.root.join(SETTINGS_FILE))?;
            self.settings = next;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{FakeLoader, TempDir};

    fn root_with(versions: &[(&str, &str)]) -> TempDir {
        let root = TempDir::new("manager");
        for (id, version) in versions {
            root.write(
                &format!("{id}/{version}/plugin.toml"),
                &format!(
                    "id = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\nkind = \"analytics\"\nrequires_contracts_major = 0\nlibrary = \"fake\"\n"
                ),
            );
        }
        root
    }

    fn version(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn load_all_picks_latest_version() {
        let root = root_with(&[("p.a", "0.1.0"), ("p.a", "0.2.0"), ("p.b", "1.0.0")]);
        let mut manager = PluginManager::new(root.path(), FakeLoader::default()).unwrap();
        let report = manager.load_all().unwrap();
        assert_eq!(report.loaded, vec!["p.a@0.2.0", "p.b@1.0.0"]);
        assert_eq!(manager.registry().analyzers().len(), 2);
        assert_eq!(manager.registry().meta("p.a").unwrap().version, "0.2.0");
    }

    #[test]
    fn rollback_and_upgrade_switch_versions_and_pin() {
        let root = root_with(&[("p.a", "0.1.0"), ("p.a", "0.2.0")]);
        let loader = FakeLoader::default();
        let mut manager = PluginManager::new(root.path(), loader.clone()).unwrap();
        manager.load_all().unwrap();

        assert_eq!(manager.rollback("p.a").unwrap(), version("0.1.0"));
        assert_eq!(manager.registry().meta("p.a").unwrap().version, "0.1.0");
        assert_eq!(loader.shutdowns(), 1);
        assert!(manager.rollback("p.a").is_err());

        let restarted = PluginManager::new(root.path(), FakeLoader::default());
        let mut restarted = restarted.unwrap();
        restarted.load_all().unwrap();
        assert_eq!(restarted.registry().meta("p.a").unwrap().version, "0.1.0");

        restarted.upgrade("p.a", version("0.2.0")).unwrap();
        assert_eq!(restarted.registry().meta("p.a").unwrap().version, "0.2.0");
    }

    #[test]
    fn failed_upgrade_keeps_old_version() {
        let root = root_with(&[("p.a", "0.1.0"), ("p.a", "0.2.0")]);
        let loader = FakeLoader::default();
        let mut manager = PluginManager::new(root.path(), loader.clone()).unwrap();
        manager.upgrade("p.a", version("0.1.0")).unwrap();

        loader.fail_init("0.2.0");
        assert!(manager.upgrade("p.a", version("0.2.0")).is_err());
        assert_eq!(manager.registry().meta("p.a").unwrap().version, "0.1.0");
        assert_eq!(
            manager.registry().state("p.a").unwrap(),
            PluginState::Enabled
        );
        let view = &manager.overview().plugins[0];
        assert!(view.error.as_deref().unwrap().contains("Loaded -> Failed"));
    }

    #[test]
    fn disabled_and_unloaded_choices_persist() {
        let root = root_with(&[("p.a", "1.0.0"), ("p.b", "1.0.0")]);
        let mut manager = PluginManager::new(root.path(), FakeLoader::default()).unwrap();
        manager.load_all().unwrap();
        manager.set_enabled("p.a", false).unwrap();
        manager.unload("p.b").unwrap();
        assert!(!manager.registry().contains("p.b"));

        let mut restarted = PluginManager::new(root.path(), FakeLoader::default()).unwrap();
        let report = restarted.load_all().unwrap();
        assert_eq!(report.loaded, vec!["p.a@1.0.0"]);
        assert_eq!(
            restarted.registry().state("p.a").unwrap(),
            PluginState::Disabled
        );
        let views = restarted.overview().plugins;
        assert_eq!(views[1].state, PluginState::Unloaded);

        restarted.load("p.b").unwrap();
        assert!(restarted.registry().contains("p.b"));
        assert!(!restarted.settings().unloaded.contains("p.b"));
    }

    #[test]
    fn load_failure_is_reported_not_fatal() {
        let root = root_with(&[("p.a", "1.0.0"), ("p.b", "1.0.0")]);
        let loader = FakeLoader::default();
        loader.fail_load("p.a");
        let mut manager = PluginManager::new(root.path(), loader).unwrap();
        let report = manager.load_all().unwrap();
        assert_eq!(report.loaded, vec!["p.b@1.0.0"]);
        assert!(report.failed.contains_key("p.a"));
        let view = &manager.overview().plugins[0];
        assert_eq!(view.state, PluginState::Failed);
    }

    #[test]
    fn reload_runs_shutdown_then_init() {
        let root = root_with(&[("p.a", "1.0.0")]);
        let loader = FakeLoader::default();
        let mut manager = PluginManager::new(root.path(), loader.clone()).unwrap();
        manager.load_all().unwrap();
        manager.reload("p.a").unwrap();
        assert_eq!(loader.inits(), 2);
        assert_eq!(loader.shutdowns(), 1);
        assert!(manager.reload("missing").is_err());
    }
}
