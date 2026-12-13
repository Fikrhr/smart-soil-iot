//! Optional build-from-source step: compiles a plugin crate with Cargo into a `cdylib`.
//!
//! Building runs the plugin's build scripts and procedural macros, which can execute arbitrary
//! code. Only enable it for plugin sources you trust.

use std::path::PathBuf;
use std::process::Command;

use soil_contracts::{ContractError, Result};

use crate::manifest::ManifestFile;

/// Runs `cargo build --release` for plugins that declare a `source` directory.
#[derive(Debug, Clone)]
pub struct SourceBuilder {
    /// Cargo executable. Defaults to `$CARGO`, then `cargo`.
    pub cargo: PathBuf,
    /// Pass `--offline` so builds use only cached dependencies.
    pub offline: bool,
}

impl Default for SourceBuilder {
    fn default() -> Self {
        Self {
            cargo: std::env::var_os("CARGO")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("cargo")),
            offline: false,
        }
    }
}

impl SourceBuilder {
    /// Builds the plugin and returns the path of the produced library.
    pub fn build(&self, file: &ManifestFile) -> Result<PathBuf> {
        let source = file.source_dir().ok_or_else(|| {
            ContractError::Plugin(format!(
                "plugin {} has no library and no source directory",
                file.manifest.id
            ))
        })?;
        let cargo_toml = source.join("Cargo.toml");
        if !cargo_toml.is_file() {
            return Err(ContractError::Plugin(format!(
                "plugin {}: {} not found",
                file.manifest.id,
                cargo_toml.display()
            )));
        }

        let mut command = Command::new(&self.cargo);
        command
            .arg("build")
            .arg("--release")
            .arg("--lib")
            .arg("--manifest-path")
            .arg(&cargo_toml)
            .env("CARGO_TARGET_DIR", source.join("target"));
        if self.offline {
            command.arg("--offline");
        }
        let output = command.output().map_err(|error| {
            ContractError::Plugin(format!("cannot run {}: {error}", self.cargo.display()))
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let tail: Vec<&str> = stderr.lines().rev().take(15).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            return Err(ContractError::Plugin(format!(
                "building plugin {} failed:\n{}",
                file.manifest.id,
                tail.join("\n")
            )));
        }

        file.find_library().ok_or_else(|| {
            ContractError::Plugin(format!(
                "build of plugin {} succeeded but {} was not produced",
                file.manifest.id,
                file.manifest.library_file_name()
            ))
        })
    }
}
