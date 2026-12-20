//! Element repository model (`elements/*.yml`) and usage tracking (E06-S02, E06-S04).
use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::testcase::{Locator, Test};
use crate::workspace::Extra;

pub const ELEMENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ElementKeyError {
    #[error("invalid element key '{0}': expected '<file>.<name>' with ASCII letters, digits, '_' or '-'")]
    Invalid(String),
}

/// Validated `<file>.<name>` element reference (no dots inside `<name>`, no path traversal).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ElementRefKey {
    pub file: String,
    pub name: String,
}

fn valid_segment(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl ElementRefKey {
    pub fn parse(key: &str) -> Result<Self, ElementKeyError> {
        let mut parts = key.split('.');
        let Some(file) = parts.next() else {
            return Err(ElementKeyError::Invalid(key.to_owned()));
        };
        let Some(name) = parts.next() else {
            return Err(ElementKeyError::Invalid(key.to_owned()));
        };
        if parts.next().is_some() || !valid_segment(file) || !valid_segment(name) {
            return Err(ElementKeyError::Invalid(key.to_owned()));
        }
        Ok(Self {
            file: file.to_owned(),
            name: name.to_owned(),
        })
    }

    pub fn full_key(&self) -> String {
        format!("{}.{}", self.file, self.name)
    }
}

impl fmt::Display for ElementRefKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.file, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementFile {
    pub schema_version: u32,
    #[serde(default)]
    pub elements: BTreeMap<String, ElementEntry>,
    #[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: Extra,
}

impl Default for ElementFile {
    fn default() -> Self {
        Self {
            schema_version: ELEMENT_SCHEMA_VERSION,
            elements: BTreeMap::new(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub locators: Vec<Locator>,
    #[serde(flatten, default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ElementUsage {
    pub test_path: String,
    pub step_id: String,
    pub step_index: usize,
}

/// Computes which tests and steps reference each element key (`<file>.<name>`).
pub fn compute_element_usage(tests: &[(String, &Test)]) -> BTreeMap<String, Vec<ElementUsage>> {
    let mut usage: BTreeMap<String, Vec<ElementUsage>> = BTreeMap::new();
    for (test_path, test) in tests {
        for (idx, step) in test.steps.iter().enumerate() {
            if let Some(el_key) = step.target.as_ref().and_then(|t| t.element.as_ref()) {
                usage.entry(el_key.clone()).or_default().push(ElementUsage {
                    test_path: test_path.clone(),
                    step_id: step.id.clone(),
                    step_index: idx,
                });
            }
        }
    }
    usage
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_element_keys() {
        let k = ElementRefKey::parse("login.submit_btn").unwrap();
        assert_eq!(k.file, "login");
        assert_eq!(k.name, "submit_btn");
        assert_eq!(k.full_key(), "login.submit_btn");

        assert!(ElementRefKey::parse("login").is_err());
        assert!(ElementRefKey::parse("login.a.b").is_err());
        assert!(ElementRefKey::parse("../evil.a").is_err());
        assert!(ElementRefKey::parse(".name").is_err());
    }
}
