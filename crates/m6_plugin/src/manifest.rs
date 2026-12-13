//! `plugin.toml` manifest: metadata, library location and optional source for building.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use soil_contracts::{ContractError, PluginKind, PluginMeta, Result};

use crate::version::Version;

/// File name every plugin directory must contain.
pub const MANIFEST_FILE: &str = "plugin.toml";

/// Contents of a `plugin.toml` file.
///
/// ```toml
/// id = "m4.threshold_risk"
/// name = "Threshold risk analyzer"
/// version = "0.1.0"
/// kind = "analytics"
/// description = "..."
/// requires_contracts_major = 0
/// library = "analytics_threshold"
/// source = "."
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Unique plugin id, for example `"m4.threshold_risk"`.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Plugin version, `MAJOR.MINOR.PATCH`.
    pub version: String,
    /// Plugin category.
    pub kind: PluginKind,
    /// Short description shown in the management interface.
    #[serde(default)]
    pub description: String,
    /// Major version of `soil_contracts` the plugin needs.
    pub requires_contracts_major: u32,
    /// Library name without platform prefix or suffix, usually the crate name.
    pub library: String,
    /// Optional Cargo crate directory, relative to the manifest, used to build from source.
    #[serde(default)]
    pub source: Option<PathBuf>,
}

impl Manifest {
    /// Parses manifest text.
    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text)
            .map_err(|error| ContractError::Validation(format!("invalid manifest: {error}")))
    }

    /// Metadata in the contract format.
    pub fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: self.id.clone(),
            name: self.name.clone(),
            version: self.version.clone(),
            kind: self.kind,
            description: self.description.clone(),
            requires_contracts_major: self.requires_contracts_major,
        }
    }

    /// Parsed [`Version`] of the plugin.
    pub fn parsed_version(&self) -> Result<Version> {
        self.version.parse()
    }

    /// Checks fields and contract compatibility.
    pub fn validate(&self) -> Result<()> {
        let id_ok = !self.id.is_empty()
            && self.id.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            });
        if !id_ok {
            return Err(ContractError::Validation(format!(
                "invalid plugin id {:?}: use lowercase letters, digits, '.', '_' or '-'",
                self.id
            )));
        }
        if self.name.trim().is_empty() {
            return Err(ContractError::Validation(format!(
                "plugin {} has an empty name",
                self.id
            )));
        }
        self.parsed_version()?;
        let library_ok = !self.library.is_empty()
            && self
                .library
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
        if !library_ok {
            return Err(ContractError::Validation(format!(
                "plugin {} has an invalid library name {:?}",
                self.id, self.library
            )));
        }
        if !self.meta().is_compatible() {
            return Err(ContractError::Plugin(format!(
                "plugin {} requires contracts major {}, host provides {}",
                self.id,
                self.requires_contracts_major,
                soil_contracts::CONTRACTS_VERSION
            )));
        }
        Ok(())
    }

    /// Platform file name of the library, for example `libanalytics_threshold.so`.
    pub fn library_file_name(&self) -> String {
        format!("{DLL_PREFIX}{}{DLL_SUFFIX}", self.library.replace('-', "_"))
    }
}

/// A manifest together with the directory it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFile {
    /// Parsed manifest.
    pub manifest: Manifest,
    /// Directory containing `plugin.toml`.
    pub dir: PathBuf,
}

impl ManifestFile {
    /// Reads and parses `dir/plugin.toml`.
    pub fn read(dir: &Path) -> Result<Self> {
        let path = dir.join(MANIFEST_FILE);
        let text = std::fs::read_to_string(&path).map_err(|error| {
            ContractError::Storage(format!("cannot read {}: {error}", path.display()))
        })?;
        Ok(Self {
            manifest: Manifest::parse(&text)?,
            dir: dir.to_path_buf(),
        })
    }

    /// Path of the manifest file.
    pub fn path(&self) -> PathBuf {
        self.dir.join(MANIFEST_FILE)
    }

    /// Absolute source crate directory, when the manifest declares one.
    pub fn source_dir(&self) -> Option<PathBuf> {
        self.manifest
            .source
            .as_ref()
            .map(|source| self.dir.join(source))
    }

    /// Where a prebuilt library is looked up, in order: next to the manifest, then in the
    /// source crate's `target/release` directory.
    pub fn library_candidates(&self) -> Vec<PathBuf> {
        let file = self.manifest.library_file_name();
        let mut candidates = vec![self.dir.join(&file)];
        if let Some(source) = self.source_dir() {
            candidates.push(source.join("target").join("release").join(&file));
        }
        candidates
    } // !.Fix

    /// First existing library candidate.
    pub fn find_library(&self) -> Option<PathBuf> {
        self.library_candidates()
            .into_iter()
            .find(|path| path.is_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
        id = "m6.demo"
        name = "Demo"
        version = "0.2.0"
        kind = "plant_module"
        requires_contracts_major = 0
        library = "demo-plugin"
        source = "."
    "#;

    #[test]
    fn parses_valid_manifest() {
        let manifest = Manifest::parse(VALID).unwrap();
        manifest.validate().unwrap();
        assert_eq!(manifest.kind, PluginKind::PlantModule);
        assert_eq!(manifest.meta().version, "0.2.0");
        assert!(manifest.library_file_name().contains("demo_plugin"));
    }

    #[test]
    fn rejects_unknown_fields_and_bad_values() {
        assert!(Manifest::parse(&format!("{VALID}\nextra = 1")).is_err());
        let bad_version = VALID.replace("0.2.0", "latest");
        assert!(Manifest::parse(&bad_version).unwrap().validate().is_err());
        let bad_id = VALID.replace("m6.demo", "M6 Demo");
        assert!(Manifest::parse(&bad_id).unwrap().validate().is_err());
        let incompatible = VALID.replace(
            "requires_contracts_major = 0",
            "requires_contracts_major = 9",
        );
        assert!(matches!(
            Manifest::parse(&incompatible).unwrap().validate(),
            Err(ContractError::Plugin(_))
        ));
    }

    #[test]
    fn library_candidates_include_source_target() {
        let file = ManifestFile {
            manifest: Manifest::parse(VALID).unwrap(),
            dir: PathBuf::from("/plugins/demo"),
        };
        let candidates = file.library_candidates();
        assert_eq!(candidates.len(), 2);
        assert!(candidates[1].starts_with("/plugins/demo/./target/release"));
    }
}
