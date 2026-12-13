//! Plugin lifecycle states and the transitions allowed between them.

use serde::{Deserialize, Serialize};
use soil_contracts::{ContractError, Result};

/// Lifecycle state of a plugin.
///
/// ```text
/// Discovered -> Validated -> Loaded -> Ready -> Enabled <-> Disabled -> Unloaded
///      |            |          |                  |
///      v            v          v                  v
///   Rejected      Failed     Failed             Failed
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginState {
    /// A manifest was found.
    Discovered,
    /// The manifest passed validation and compatibility checks.
    Validated,
    /// The manifest or library was refused; nothing is loaded.
    Rejected,
    /// The library is mapped and its ABI and descriptor match.
    Loaded,
    /// The init hook succeeded and capabilities are registered.
    Ready,
    /// Capabilities are served to the platform.
    Enabled,
    /// Capabilities are hidden from the platform.
    Disabled,
    /// Loading, init or repeated calls failed.
    Failed,
    /// The shutdown hook ran and the plugin was removed.
    Unloaded,
}

impl PluginState {
    /// Whether moving from `self` to `next` is a legal lifecycle step.
    pub fn can_transition_to(self, next: PluginState) -> bool {
        use PluginState::*;
        matches!(
            (self, next),
            (Discovered, Validated | Rejected)
                | (Validated, Loaded | Rejected | Failed)
                | (Loaded, Ready | Failed)
                | (Ready, Enabled | Disabled | Failed)
                | (Enabled, Disabled | Failed | Unloaded)
                | (Disabled, Enabled | Unloaded)
                | (Failed, Enabled | Disabled | Unloaded)
                | (Rejected | Unloaded, Discovered)
        )
    }

    /// Returns `next` when the transition is legal, otherwise an error.
    pub fn transition(self, next: PluginState) -> Result<PluginState> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(ContractError::Plugin(format!(
                "illegal lifecycle transition {self:?} -> {next:?}"
            )))
        }
    }

    /// Whether the plugin's capabilities are served.
    pub fn is_active(self) -> bool {
        self == PluginState::Enabled
    }
}

#[cfg(test)]
mod tests {
    use super::PluginState::*;

    #[test]
    fn happy_path_is_legal() {
        let mut state = Discovered;
        for next in [
            Validated, Loaded, Ready, Enabled, Disabled, Enabled, Unloaded, Discovered,
        ] {
            state = state.transition(next).unwrap();
        }
        assert_eq!(state, Discovered);
    }

    #[test]
    fn shortcuts_are_illegal() {
        assert!(Discovered.transition(Enabled).is_err());
        assert!(Rejected.transition(Loaded).is_err());
        assert!(Unloaded.transition(Enabled).is_err());
        assert!(Loaded.transition(Enabled).is_err());
    }

    #[test]
    fn failed_plugin_can_recover_or_unload() {
        assert!(Failed.can_transition_to(Enabled));
        assert!(Failed.can_transition_to(Unloaded));
        assert!(Enabled.is_active() && !Disabled.is_active());
    }
}
