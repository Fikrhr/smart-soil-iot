//! The stable C ABI shared by the host and every dynamic plugin.
//!
//! A plugin is a `cdylib` that exports the symbols named here. Every value that crosses the
//! boundary is a NUL-terminated UTF-8 JSON string, so the host and the plugin may be built with
//! different compilers. Strings returned by a plugin must be released with its
//! [`SYMBOL_FREE`] function, never by the host allocator.

use std::ffi::c_char;

use serde::{Deserialize, Serialize};
use soil_contracts::{AnalysisResult, GrowthStage, PlantId, PluginKind, PluginMeta};

/// Version of this ABI. The host refuses a library that reports a different value.
pub const ABI_VERSION: u32 = 1;

/// `extern "C" fn() -> u32`: returns the ABI version the plugin was built against.
pub const SYMBOL_ABI_VERSION: &str = "soil_plugin_abi_version";
/// `extern "C" fn() -> *mut c_char`: returns an [`Envelope`] holding a [`Descriptor`].
pub const SYMBOL_DESCRIBE: &str = "soil_plugin_describe";
/// `extern "C" fn() -> *mut c_char`: runs the plugin init hook and returns an [`Envelope`].
pub const SYMBOL_INIT: &str = "soil_plugin_init";
/// `extern "C" fn() -> *mut c_char`: runs the plugin shutdown hook and returns an [`Envelope`].
pub const SYMBOL_SHUTDOWN: &str = "soil_plugin_shutdown";
/// `extern "C" fn(method, input) -> *mut c_char`: invokes a capability and returns an [`Envelope`].
pub const SYMBOL_CALL: &str = "soil_plugin_call";
/// `extern "C" fn(*mut c_char)`: releases a string previously returned by the plugin.
pub const SYMBOL_FREE: &str = "soil_plugin_free";

/// Method name for [`soil_contracts::Analyzer::analyze`]. Input: `ReadingWindow`.
pub const METHOD_ANALYZE: &str = "analyze";
/// Method name for [`soil_contracts::RuleEvaluator::evaluate`]. Input: [`EvaluateRequest`].
pub const METHOD_EVALUATE: &str = "evaluate";

/// Signature of [`SYMBOL_ABI_VERSION`].
pub type AbiVersionFn = unsafe extern "C" fn() -> u32;
/// Signature of [`SYMBOL_DESCRIBE`], [`SYMBOL_INIT`] and [`SYMBOL_SHUTDOWN`].
pub type StringFn = unsafe extern "C" fn() -> *mut c_char;
/// Signature of [`SYMBOL_CALL`].
pub type CallFn = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_char;
/// Signature of [`SYMBOL_FREE`].
pub type FreeFn = unsafe extern "C" fn(*mut c_char);

/// Result wrapper used for every JSON value returned across the boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Envelope<T> {
    /// The call succeeded.
    Ok(T),
    /// The call failed with a human-readable reason.
    Err(String),
}

impl<T> Envelope<T> {
    /// Converts the envelope into a standard result.
    pub fn into_result(self) -> soil_contracts::Result<T> {
        match self {
            Envelope::Ok(value) => Ok(value),
            Envelope::Err(reason) => Err(soil_contracts::ContractError::Plugin(reason)),
        }
    }
}

impl<T> From<soil_contracts::Result<T>> for Envelope<T> {
    fn from(result: soil_contracts::Result<T>) -> Self {
        match result {
            Ok(value) => Envelope::Ok(value),
            Err(error) => Envelope::Err(error.to_string()),
        }
    }
}

/// Which contract trait a plugin implements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Implements [`soil_contracts::Analyzer`].
    Analyzer,
    /// Implements [`soil_contracts::RuleEvaluator`].
    RuleEvaluator,
}

impl Capability {
    /// The capability a plugin of the given kind must provide.
    pub fn for_kind(kind: PluginKind) -> Self {
        match kind {
            PluginKind::Analytics | PluginKind::AiModel => Capability::Analyzer,
            PluginKind::ExpertRules | PluginKind::PlantModule => Capability::RuleEvaluator,
        }
    }
}

/// Self-description reported by a loaded library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Descriptor {
    /// Plugin metadata as compiled into the library.
    pub meta: PluginMeta,
    /// The capability the library exports.
    pub capability: Capability,
    /// `soil_contracts::CONTRACTS_VERSION` the library was built with.
    pub contracts_version: String,
}

/// Input of [`METHOD_EVALUATE`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluateRequest {
    /// Plant the recommendation is for.
    pub plant: PlantId,
    /// Current growth stage of the plant.
    pub stage: GrowthStage,
    /// Analysis produced by an analytics plugin.
    pub analysis: AnalysisResult,
}

/// Major component of a semver string, or `None` when it cannot be parsed.
pub fn major_of(version: &str) -> Option<u32> {
    version.split('.').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_round_trips_through_json() {
        let ok: Envelope<u32> = Envelope::Ok(7);
        let text = serde_json::to_string(&ok).unwrap();
        assert_eq!(text, r#"{"ok":7}"#);
        let back: Envelope<u32> = serde_json::from_str(&text).unwrap();
        assert_eq!(back.into_result().unwrap(), 7);

        let err: Envelope<u32> = serde_json::from_str(r#"{"err":"boom"}"#).unwrap();
        assert!(err.into_result().is_err());
    }

    #[test]
    fn capability_follows_kind() {
        assert_eq!(
            Capability::for_kind(PluginKind::AiModel),
            Capability::Analyzer
        );
        assert_eq!(
            Capability::for_kind(PluginKind::PlantModule),
            Capability::RuleEvaluator
        );
    }

    #[test]
    fn major_is_parsed() {
        assert_eq!(major_of("0.1.0"), Some(0));
        assert_eq!(major_of("12.0.3"), Some(12));
        assert_eq!(major_of("x"), None);
    }
}
