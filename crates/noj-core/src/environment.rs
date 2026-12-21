//! Environment file model (`environments/<name>.yml`; E08-S02).
use crate::workspace::Extra;
use serde::{Deserialize, Serialize};
use serde_json::Map;
use std::collections::{BTreeMap, BTreeSet};

pub const ENV_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRateLimit {
    pub max_logins: u32,
    pub window_seconds: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentFile {
    pub schema_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<String, String>,
    /// Declared secret names for this environment (names only, never values).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub secrets: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_rate_limit: Option<LoginRateLimit>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Extra,
}

impl EnvironmentFile {
    pub fn new(name: String) -> Self {
        Self {
            schema_version: ENV_SCHEMA_VERSION,
            name,
            base_url: None,
            variables: BTreeMap::new(),
            secrets: BTreeSet::new(),
            login_rate_limit: None,
            extra: Extra::new(),
        }
    }
}

/// Validates an environment name: 1..=64 ASCII `[A-Za-z0-9_-]`.
pub fn validate_environment_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 {
        return Err("environment name must be 1..=64 characters".to_owned());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(
            "environment name may only contain ASCII letters, digits, '_' or '-'".to_owned(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_validation() {
        assert!(validate_environment_name("staging").is_ok());
        assert!(validate_environment_name("uat_2026-01").is_ok());
        assert!(validate_environment_name("").is_err());
        assert!(validate_environment_name("..").is_err());
        assert!(validate_environment_name("../prod").is_err());
        assert!(validate_environment_name("a/b").is_err());
        assert!(validate_environment_name("a b").is_err());
        assert!(validate_environment_name(&"a".repeat(65)).is_err());
    }
}
