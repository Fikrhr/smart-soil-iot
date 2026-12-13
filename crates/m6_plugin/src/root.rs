//! Choice of the plugin directory: a command-line argument, then the [`PLUGIN_DIR_ENV`]
//! environment variable, then [`default_plugin_dir`].
//!
//! A configured directory that does not exist falls back to the default, and the reason is kept
//! so the management interface can show it.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Environment variable that overrides the plugin directory.
pub const PLUGIN_DIR_ENV: &str = "M6_PLUGIN_DIR";

/// The `plugins` folder shipped with this crate.
pub fn default_plugin_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugins")
}

/// Where the plugin directory setting came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RootSource {
    /// Command-line argument.
    Argument,
    /// The [`PLUGIN_DIR_ENV`] environment variable.
    Environment,
    /// [`default_plugin_dir`].
    Default,
}

/// Resolved plugin directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PluginRoot {
    /// Directory to scan.
    pub path: PathBuf,
    /// Setting that chose it.
    pub source: RootSource,
    /// Why a configured directory was replaced by the default, if it was.
    pub fallback_reason: Option<String>,
}

impl PluginRoot {
    /// Resolves from `argument`, then [`PLUGIN_DIR_ENV`], then [`default_plugin_dir`].
    pub fn resolve(argument: Option<PathBuf>) -> Self {
        Self::resolve_from(
            argument,
            std::env::var_os(PLUGIN_DIR_ENV).map(PathBuf::from),
            default_plugin_dir(),
        )
    }

    /// Resolves from explicit candidates; empty paths count as unset.
    pub fn resolve_from(
        argument: Option<PathBuf>,
        environment: Option<PathBuf>,
        default: PathBuf,
    ) -> Self {
        let configured = [
            (argument, RootSource::Argument),
            (environment, RootSource::Environment),
        ]
        .into_iter()
        .find_map(|(path, source)| {
            path.filter(|p| !p.as_os_str().is_empty())
                .map(|p| (p, source))
        });

        match configured {
            Some((path, source)) if path.is_dir() => Self {
                path,
                source,
                fallback_reason: None,
            },
            Some((path, source)) => Self {
                fallback_reason: Some(format!(
                    "{} from {} is not a directory",
                    path.display(),
                    source.label()
                )),
                ..Self::default_at(default)
            },
            None => Self::default_at(default),
        }
    }

    fn default_at(path: PathBuf) -> Self {
        Self {
            path,
            source: RootSource::Default,
            fallback_reason: None,
        }
    }

    /// Directory to scan.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl RootSource {
    fn label(self) -> &'static str {
        match self {
            RootSource::Argument => "the command line",
            RootSource::Environment => PLUGIN_DIR_ENV,
            RootSource::Default => "the default",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn argument_wins_over_environment() {
        let a = TempDir::new("root-arg");
        let e = TempDir::new("root-env");
        let root = PluginRoot::resolve_from(
            Some(a.path().to_path_buf()),
            Some(e.path().to_path_buf()),
            PathBuf::from("/default"),
        );
        assert_eq!(root.path, a.path());
        assert_eq!(root.source, RootSource::Argument);
        assert!(root.fallback_reason.is_none());
    }

    #[test]
    fn environment_is_used_without_argument() {
        let e = TempDir::new("root-env-only");
        let root = PluginRoot::resolve_from(
            Some(PathBuf::new()),
            Some(e.path().to_path_buf()),
            PathBuf::from("/default"),
        );
        assert_eq!(root.path, e.path());
        assert_eq!(root.source, RootSource::Environment);
    }

    #[test]
    fn missing_directory_falls_back_to_default() {
        let root = PluginRoot::resolve_from(
            None,
            Some(PathBuf::from("/definitely/not/here")),
            PathBuf::from("/default"),
        );
        assert_eq!(root.path, PathBuf::from("/default"));
        assert_eq!(root.source, RootSource::Default);
        assert!(root
            .fallback_reason
            .unwrap()
            .contains("/definitely/not/here"));
    }

    #[test]
    fn nothing_configured_uses_default() {
        let root = PluginRoot::resolve_from(None, None, PathBuf::from("/default"));
        assert_eq!(root, PluginRoot::default_at(PathBuf::from("/default")));
    }
}
