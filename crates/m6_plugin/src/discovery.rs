//! Discovery of plugin manifests in a plugin root directory.
//!
//! Supported layouts:
//! - `<root>/<plugin>/plugin.toml` for a single version.
//! - `<root>/<plugin>/<version>/plugin.toml` for side-by-side versions.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use soil_contracts::{ContractError, Result};

use crate::manifest::{ManifestFile, MANIFEST_FILE};
use crate::version::Version;

/// A manifest that could not be accepted, kept so the interface can explain why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rejection {
    /// Path of the offending manifest or directory.
    pub path: PathBuf,
    /// Plugin id, when the manifest could be parsed.
    pub id: Option<String>,
    /// Why it was rejected.
    pub reason: String,
}

/// Result of scanning a plugin root.
#[derive(Debug, Clone, Default)]
pub struct Discovery {
    /// Valid manifests grouped by plugin id, each list sorted by ascending version.
    pub plugins: BTreeMap<String, Vec<(Version, ManifestFile)>>,
    /// Manifests that failed parsing or validation.
    pub rejected: Vec<Rejection>,
}

impl Discovery {
    /// Manifest of an exact version.
    pub fn find(&self, id: &str, version: Version) -> Option<&ManifestFile> {
        self.plugins
            .get(id)?
            .iter()
            .find(|(v, _)| *v == version)
            .map(|(_, file)| file)
    }

    /// Highest available version of a plugin.
    pub fn latest(&self, id: &str) -> Option<&(Version, ManifestFile)> {
        self.plugins.get(id)?.last()
    }

    /// All available versions of a plugin, ascending.
    pub fn versions(&self, id: &str) -> Vec<Version> {
        self.plugins
            .get(id)
            .map(|list| list.iter().map(|(v, _)| *v).collect())
            .unwrap_or_default()
    }
}

/// Scans `root` and validates every manifest found.
pub fn discover(root: &Path) -> Result<Discovery> {
    let mut discovery = Discovery::default();
    for dir in candidate_dirs(root)? {
        match ManifestFile::read(&dir).and_then(|file| {
            file.manifest.validate()?;
            Ok(file)
        }) {
            Ok(file) => accept(&mut discovery, file),
            Err(error) => discovery.rejected.push(Rejection {
                id: ManifestFile::read(&dir).ok().map(|f| f.manifest.id),
                path: dir.join(MANIFEST_FILE),
                reason: error.to_string(),
            }),
        }
    }
    Ok(discovery)
} // !.Fix

fn accept(discovery: &mut Discovery, file: ManifestFile) {
    let Ok(version) = file.manifest.parsed_version() else {
        return;
    };
    let list = discovery
        .plugins
        .entry(file.manifest.id.clone())
        .or_default();
    if list.iter().any(|(v, _)| *v == version) {
        discovery.rejected.push(Rejection {
            path: file.path(),
            id: Some(file.manifest.id.clone()),
            reason: format!("duplicate version {version} of plugin {}", file.manifest.id),
        });
        return;
    }
    list.push((version, file));
    list.sort_by_key(|(v, _)| *v);
}

fn candidate_dirs(root: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for plugin_dir in sub_dirs(root)? {
        if plugin_dir.join(MANIFEST_FILE).is_file() {
            dirs.push(plugin_dir);
            continue;
        }
        for version_dir in sub_dirs(&plugin_dir)? {
            if version_dir.join(MANIFEST_FILE).is_file() {
                dirs.push(version_dir);
            }
        }
    }
    dirs.sort();
    Ok(dirs)
}

fn sub_dirs(dir: &Path) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).map_err(|error| {
        ContractError::Storage(format!("cannot read {}: {error}", dir.display()))
    })?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden_or_build = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.') || n == "target" || n == "src");
        if path.is_dir() && !hidden_or_build {
            dirs.push(path);
        }
    }
    Ok(dirs)
} // !.Fix

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn manifest(id: &str, version: &str) -> String {
        format!(
            "id = \"{id}\"\nname = \"N\"\nversion = \"{version}\"\nkind = \"analytics\"\nrequires_contracts_major = 0\nlibrary = \"x\"\n"
        )
    }

    #[test]
    fn finds_flat_and_versioned_layouts() {
        let root = TempDir::new("discover");
        root.write("flat/plugin.toml", &manifest("a.flat", "1.0.0"));
        root.write("multi/0.1.0/plugin.toml", &manifest("a.multi", "0.1.0"));
        root.write("multi/0.2.0/plugin.toml", &manifest("a.multi", "0.2.0"));
        root.write("empty/readme.txt", "no manifest");

        let found = discover(root.path()).unwrap();
        assert!(found.rejected.is_empty(), "{:?}", found.rejected);
        assert_eq!(found.plugins.len(), 2);
        assert_eq!(found.latest("a.multi").unwrap().0.to_string(), "0.2.0");
        assert_eq!(found.versions("a.multi").len(), 2);
    }

    #[test]
    fn rejects_invalid_and_duplicate_manifests() {
        let root = TempDir::new("reject");
        root.write("bad/plugin.toml", "id = ");
        root.write("one/plugin.toml", &manifest("a.dup", "1.0.0"));
        root.write("two/plugin.toml", &manifest("a.dup", "1.0.0"));
        root.write(
            "old/plugin.toml",
            &manifest("a.old", "1.0.0").replace("= 0", "= 7"),
        );

        let found = discover(root.path()).unwrap();
        assert_eq!(found.plugins.len(), 1);
        assert_eq!(found.rejected.len(), 3);
        assert!(found
            .rejected
            .iter()
            .any(|r| r.reason.contains("duplicate")));
        assert!(found
            .rejected
            .iter()
            .any(|r| r.id.as_deref() == Some("a.old")));
    }

    #[test]
    fn missing_root_is_an_error() {
        assert!(discover(Path::new("/definitely/not/here")).is_err());
    }
}
