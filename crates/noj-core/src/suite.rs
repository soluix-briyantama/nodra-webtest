//! Suite file model (`suites/<name>.yml`) and tag expression matcher (E09).
use crate::workspace::Extra;
use serde::{Deserialize, Serialize};
use serde_json::Map;

pub const SUITE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkersSpec {
    Fixed(u32),
    Auto(String),
}

impl WorkersSpec {
    pub fn requested_count(&self) -> Option<u32> {
        match self {
            Self::Fixed(n) => Some(*n),
            Self::Auto(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuiteFile {
    pub schema_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_expression: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardown: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fail_fast: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workers: Option<WorkersSpec>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Extra,
}

impl SuiteFile {
    pub fn new(name: String) -> Self {
        Self {
            schema_version: SUITE_SCHEMA_VERSION,
            name,
            ..Self::default()
        }
    }
}

/// Validates a suite name: 1..=64 ASCII `[A-Za-z0-9_-]`.
pub fn validate_suite_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 {
        return Err("suite name must be 1..=64 characters".to_owned());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("suite name may only contain ASCII letters, digits, '_' or '-'".to_owned());
    }
    Ok(())
}

/// Validates suite invariants: never both `tests` and `tagExpression`, at least one selector, valid `workers`.
pub fn validate_suite(suite: &SuiteFile) -> Vec<String> {
    let mut errs = Vec::new();
    if let Err(e) = validate_suite_name(&suite.name) {
        errs.push(e);
    }
    let has_tests = !suite.tests.is_empty();
    let has_tags = suite
        .tag_expression
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    if has_tests && has_tags {
        errs.push("suite cannot specify both 'tests' and 'tagExpression'".to_owned());
    }
    if !has_tests && !has_tags {
        errs.push("suite must specify either 'tests' or 'tagExpression'".to_owned());
    }
    if let Some(w) = &suite.workers {
        match w {
            WorkersSpec::Fixed(n) if !(1..=64).contains(n) => {
                errs.push("workers must be between 1 and 64".to_owned());
            }
            WorkersSpec::Auto(s) if !s.eq_ignore_ascii_case("auto") => {
                errs.push(format!(
                    "invalid workers value '{s}'; expected integer or 'auto'"
                ));
            }
            _ => {}
        }
    }
    errs
}

/// Matches a tag expression against a test's tag list.
/// Supports `OR` (or `||`), `AND` (or `&&`, whitespace, comma), and `!tag` / `NOT tag`.
pub fn match_tag_expression(expr: &str, tags: &[String]) -> bool {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return false;
    }
    let has_tag = |needle: &str| tags.iter().any(|t| t.eq_ignore_ascii_case(needle));
    // Split on top-level OR / ||
    let normalized = trimmed.replace("||", " OR ").replace("&&", " AND ");
    let tokens: Vec<&str> = normalized
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return false;
    }

    // Evaluate OR of AND-clauses
    let mut clause_ok = true;
    let mut clause_has_term = false;
    let mut negate_next = false;
    for tok in tokens {
        if tok.eq_ignore_ascii_case("OR") {
            if clause_has_term && clause_ok {
                return true;
            }
            clause_ok = true;
            clause_has_term = false;
            negate_next = false;
            continue;
        }
        if tok.eq_ignore_ascii_case("AND") {
            continue;
        }
        if tok.eq_ignore_ascii_case("NOT") {
            negate_next = !negate_next;
            continue;
        }
        let (neg, raw_tag) = if let Some(rest) = tok.strip_prefix('!') {
            (!negate_next, rest)
        } else {
            (negate_next, tok)
        };
        negate_next = false;
        if raw_tag.is_empty() {
            continue;
        }
        clause_has_term = true;
        let present = has_tag(raw_tag);
        let matched = if neg { !present } else { present };
        clause_ok = clause_ok && matched;
    }
    clause_has_term && clause_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suite_invariants() {
        let mut s = SuiteFile::new("smoke".into());
        assert!(!validate_suite(&s).is_empty());
        s.tests = vec!["login".into()];
        assert!(validate_suite(&s).is_empty());
        s.tag_expression = Some("smoke".into());
        assert!(!validate_suite(&s).is_empty());
        s.tests.clear();
        s.workers = Some(WorkersSpec::Auto("auto".into()));
        assert!(validate_suite(&s).is_empty());
        s.workers = Some(WorkersSpec::Fixed(0));
        assert!(!validate_suite(&s).is_empty());
    }

    #[test]
    fn tag_expressions() {
        let tags = vec!["smoke".into(), "auth".into()];
        assert!(match_tag_expression("smoke", &tags));
        assert!(match_tag_expression("smoke AND auth", &tags));
        assert!(match_tag_expression("smoke !slow", &tags));
        assert!(!match_tag_expression("smoke !auth", &tags));
        assert!(match_tag_expression("regression OR auth", &tags));
        assert!(!match_tag_expression("regression OR billing", &tags));
    }
}
