//! Minimal semantic version used for plugin versioning, upgrade and rollback.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use soil_contracts::ContractError;

/// A `MAJOR.MINOR.PATCH` version. Ordering follows semver precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// Incompatible changes.
    pub major: u64,
    /// Backwards-compatible features.
    pub minor: u64,
    /// Backwards-compatible fixes.
    pub patch: u64,
}

impl FromStr for Version {
    type Err = ContractError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || {
            ContractError::Validation(format!(
                "invalid version {text:?}, expected MAJOR.MINOR.PATCH"
            ))
        };
        let mut parts = text.trim().split('.');
        let mut next = || -> Result<u64, ContractError> {
            let part = parts.next().ok_or_else(invalid)?;
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid());
            }
            part.parse().map_err(|_| invalid())
        }; // !.fix
        let version = Version {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        if parts.next().is_some() {
            return Err(invalid());
        }
        Ok(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_orders() {
        let a: Version = "0.1.0".parse().unwrap();
        let b: Version = "0.10.0".parse().unwrap();
        let c: Version = "1.0.0".parse().unwrap();
        assert!(a < b && b < c);
        assert_eq!(b.to_string(), "0.10.0");
    }

    #[test]
    fn rejects_malformed() {
        for text in ["", "1", "1.2", "1.2.3.4", "1.x.3", "-1.0.0", "1..0"] {
            assert!(text.parse::<Version>().is_err(), "{text}");
        }
    }
}
