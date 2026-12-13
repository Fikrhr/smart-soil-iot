//! M6 - Plugin framework and extensibility.
//!
//! Plugins are built separately from the platform as `cdylib` libraries and loaded at runtime
//! through a stable C ABI that exchanges JSON ([`abi`]). Plugin authors use [`sdk`] and the
//! [`export_plugin!`] macro; the host uses [`PluginManager`] to discover, validate, load,
//! enable, disable, upgrade, roll back and unload them, and [`api::router`] to expose a
//! management interface.
//!
//! Loaded plugins are served as ordinary [`soil_contracts::Analyzer`] and
//! [`soil_contracts::RuleEvaluator`] trait objects, so callers do not know whether a plugin is
//! linked statically or loaded dynamically.
//!
//! Feature `host` (default) enables the loader, manager and interface. Plugin crates depend on
//! this crate with `default-features = false` to get only the ABI and SDK.

pub mod abi;
pub mod sdk;

#[cfg(feature = "host")]
pub mod adapter;
#[cfg(feature = "host")]
pub mod api;
#[cfg(feature = "host")]
pub mod builder;
#[cfg(feature = "host")]
pub mod discovery;
#[cfg(feature = "host")]
pub mod loader;
#[cfg(feature = "host")]
pub mod manager;
#[cfg(feature = "host")]
pub mod manifest;
#[cfg(feature = "host")]
pub mod native;
#[cfg(feature = "host")]
pub mod registry;
#[cfg(feature = "host")]
pub mod root;
#[cfg(feature = "host")]
pub mod state;
#[cfg(feature = "host")]
pub mod version;

#[cfg(all(test, feature = "host"))]
mod test_support;

#[cfg(feature = "host")]
pub use builder::SourceBuilder;
#[cfg(feature = "host")]
pub use loader::{NativeLoader, PluginLoader};
#[cfg(feature = "host")]
pub use manager::{Overview, PluginManager};
#[cfg(feature = "host")]
pub use registry::PluginRegistry;
#[cfg(feature = "host")]
pub use root::{PluginRoot, RootSource};
#[cfg(feature = "host")]
pub use state::PluginState;
#[cfg(feature = "host")]
pub use version::Version;
