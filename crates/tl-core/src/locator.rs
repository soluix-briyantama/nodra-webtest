//! Typed locator kinds, fragile-locator heuristics, and stability ranking (E06-S01, E06-S04).
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::testcase::Locator;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum LocatorKind {
    #[serde(rename = "testid")]
    TestId,
    Role,
    Label,
    Placeholder,
    Text,
    Css,
    Xpath,
    Near,
}

impl LocatorKind {
    pub const DEFAULT_ORDER: [Self; 8] = [
        Self::TestId,
        Self::Role,
        Self::Label,
        Self::Placeholder,
        Self::Text,
        Self::Css,
        Self::Xpath,
        Self::Near,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TestId => "testid",
            Self::Role => "role",
            Self::Label => "label",
            Self::Placeholder => "placeholder",
            Self::Text => "text",
            Self::Css => "css",
            Self::Xpath => "xpath",
            Self::Near => "near",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "testid" | "test_id" | "data-testid" => Some(Self::TestId),
            "role" => Some(Self::Role),
            "label" => Some(Self::Label),
            "placeholder" => Some(Self::Placeholder),
            "text" => Some(Self::Text),
            "css" => Some(Self::Css),
            "xpath" => Some(Self::Xpath),
            "near" => Some(Self::Near),
            _ => None,
        }
    }
}

pub const DEFAULT_LOCATOR_ORDER: [LocatorKind; 8] = LocatorKind::DEFAULT_ORDER;

/// Parses a workspace `settings.locatorOrder` list into `LocatorKind`s, appending any missing
/// kinds in default stability order.
pub fn resolve_locator_order(configured: Option<&[String]>) -> Vec<LocatorKind> {
    let mut order = Vec::with_capacity(DEFAULT_LOCATOR_ORDER.len());
    if let Some(list) = configured {
        for item in list {
            if let Some(k) = LocatorKind::parse(item) {
                if !order.contains(&k) {
                    order.push(k);
                }
            }
        }
    }
    for k in DEFAULT_LOCATOR_ORDER {
        if !order.contains(&k) {
            order.push(k);
        }
    }
    order
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum FragileReason {
    GeneratedClassHash,
    IndexedXpath,
    DeepCssChain,
    DynamicId,
}

impl FragileReason {
    pub fn description(self) -> &'static str {
        match self {
            Self::GeneratedClassHash => "uses a generated/hashed CSS class name",
            Self::IndexedXpath => "uses positional XPath indexing ([1], [2], ...)",
            Self::DeepCssChain => "uses a deep CSS selector chain (>4 combinators)",
            Self::DynamicId => "uses a numeric/generated id",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateLocator {
    pub locator: Locator,
    pub match_count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fragile_reasons: Vec<FragileReason>,
}

impl Locator {
    pub fn parsed_kind(&self) -> Option<LocatorKind> {
        LocatorKind::parse(&self.kind)
    }

    pub fn value_str(&self) -> Option<&str> {
        self.extra.get("value").and_then(Value::as_str)
    }

    pub fn css(selector: impl Into<String>) -> Self {
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), Value::String(selector.into()));
        Self {
            kind: "css".into(),
            extra,
        }
    }

    pub fn testid(value: impl Into<String>) -> Self {
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), Value::String(value.into()));
        Self {
            kind: "testid".into(),
            extra,
        }
    }

    pub fn role(role: impl Into<String>, name: Option<String>, exact: bool) -> Self {
        let mut extra = serde_json::Map::new();
        extra.insert("role".into(), Value::String(role.into()));
        if let Some(n) = name {
            extra.insert("name".into(), Value::String(n));
        }
        if exact {
            extra.insert("exact".into(), Value::Bool(true));
        }
        Self {
            kind: "role".into(),
            extra,
        }
    }

    pub fn label(value: impl Into<String>, exact: bool) -> Self {
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), Value::String(value.into()));
        if exact {
            extra.insert("exact".into(), Value::Bool(true));
        }
        Self {
            kind: "label".into(),
            extra,
        }
    }

    pub fn placeholder(value: impl Into<String>, exact: bool) -> Self {
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), Value::String(value.into()));
        if exact {
            extra.insert("exact".into(), Value::Bool(true));
        }
        Self {
            kind: "placeholder".into(),
            extra,
        }
    }

    pub fn text(value: impl Into<String>, exact: bool) -> Self {
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), Value::String(value.into()));
        if exact {
            extra.insert("exact".into(), Value::Bool(true));
        }
        Self {
            kind: "text".into(),
            extra,
        }
    }

    pub fn xpath(expr: impl Into<String>) -> Self {
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), Value::String(expr.into()));
        Self {
            kind: "xpath".into(),
            extra,
        }
    }
}

/// Detects fragile locator patterns (E06-S04): generated class hashes, positional XPath, deep CSS.
pub fn fragile_reasons(loc: &Locator) -> Vec<FragileReason> {
    let mut reasons = Vec::new();
    match loc.parsed_kind() {
        Some(LocatorKind::Css) => {
            if let Some(sel) = loc.value_str() {
                if has_generated_class_hash(sel) {
                    reasons.push(FragileReason::GeneratedClassHash);
                }
                if css_combinator_depth(sel) > 4 {
                    reasons.push(FragileReason::DeepCssChain);
                }
                if has_dynamic_id(sel) {
                    reasons.push(FragileReason::DynamicId);
                }
            }
        }
        Some(LocatorKind::Xpath) => {
            if let Some(expr) = loc.value_str() {
                if has_indexed_xpath(expr) {
                    reasons.push(FragileReason::IndexedXpath);
                }
            }
        }
        _ => {}
    }
    reasons
}

fn has_generated_class_hash(sel: &str) -> bool {
    for part in sel.split('.').skip(1) {
        let cls: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if cls.is_empty() {
            continue;
        }
        if let Some(rest) = cls.strip_prefix("css-") {
            if rest.len() >= 5 && rest.chars().all(|c| c.is_ascii_alphanumeric()) {
                return true;
            }
        }
        if let Some(rest) = cls.strip_prefix("sc-") {
            if rest.len() >= 5 && rest.chars().all(|c| c.is_ascii_alphabetic()) {
                return true;
            }
        }
        if let Some(rest) = cls.strip_prefix("svelte-") {
            if rest.len() >= 5 && rest.chars().all(|c| c.is_ascii_alphanumeric()) {
                return true;
            }
        }
        if cls.starts_with("ng-tns-c") || cls.starts_with("ng-star-inserted") {
            return true;
        }
        // CSS module hash suffix like `_a1b2c3d` or `Button_root__3f4a9b`
        if let Some((_, suffix)) = cls.rsplit_once('_') {
            if suffix.len() >= 6
                && suffix.chars().any(|c| c.is_ascii_digit())
                && suffix.chars().all(|c| c.is_ascii_hexdigit())
            {
                return true;
            }
        }
    }
    false
}

fn has_dynamic_id(sel: &str) -> bool {
    for part in sel.split('#').skip(1) {
        let id: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if id.is_empty() {
            continue;
        }
        if id.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
        if let Some((_, tail)) = id.rsplit_once('-') {
            if tail.len() >= 4 && tail.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn css_combinator_depth(sel: &str) -> usize {
    let mut depth = 0usize;
    let mut in_bracket = false;
    let mut in_quote: Option<char> = None;
    let mut prev_sep = true;
    for ch in sel.chars() {
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            '[' => in_bracket = true,
            ']' => in_bracket = false,
            _ if in_bracket => {}
            '>' | '+' | '~' => {
                if !prev_sep {
                    depth += 1;
                    prev_sep = true;
                }
            }
            c if c.is_whitespace() => {
                if !prev_sep {
                    depth += 1;
                    prev_sep = true;
                }
            }
            ',' => {
                // Separate selector list branch: track max via recursive split if needed;
                // simple reset suffices for single-selector checks.
                prev_sep = true;
            }
            _ => prev_sep = false,
        }
    }
    depth
}

fn has_indexed_xpath(expr: &str) -> bool {
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b']' {
                end += 1;
            }
            if end < bytes.len() {
                let inner = expr[start..end].trim();
                if (!inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()))
                    || inner.contains("position()")
                    || inner == "last()"
                {
                    return true;
                }
            }
            i = end;
        }
        i += 1;
    }
    false
}

fn kind_rank(loc: &Locator, order: &[LocatorKind]) -> usize {
    loc.parsed_kind()
        .and_then(|k| order.iter().position(|x| *x == k))
        .unwrap_or(order.len())
}

/// Ranks candidate locators: unique (`match_count == 1`) before ambiguous (`> 1`) before zero (`0`),
/// then non-fragile before fragile, then by configured `order` (default: `DEFAULT_LOCATOR_ORDER`).
pub fn rank_candidates(candidates: &mut [CandidateLocator], order: &[LocatorKind]) {
    let effective = if order.is_empty() {
        &DEFAULT_LOCATOR_ORDER[..]
    } else {
        order
    };
    for c in candidates.iter_mut() {
        if c.fragile_reasons.is_empty() {
            c.fragile_reasons = fragile_reasons(&c.locator);
        }
    }
    candidates.sort_by_key(|c| {
        let match_bucket = match c.match_count {
            1 => 0u8,
            n if n > 1 => 1u8,
            _ => 2u8,
        };
        let fragile_bucket = u8::from(!c.fragile_reasons.is_empty());
        let kr = kind_rank(&c.locator, effective);
        (match_bucket, fragile_bucket, kr, c.match_count)
    });
}

/// Orders locators for engine resolution without changing their semantics.
/// Non-fragile locators are tried ahead of fragile ones, ordered by `order`.
pub fn rank_locators(locators: &[Locator], order: &[LocatorKind]) -> Vec<Locator> {
    let effective = if order.is_empty() {
        &DEFAULT_LOCATOR_ORDER[..]
    } else {
        order
    };
    let mut indexed: Vec<(usize, Locator)> = locators.iter().cloned().enumerate().collect();
    indexed.sort_by_key(|(idx, loc)| {
        let fragile_bucket = u8::from(!fragile_reasons(loc).is_empty());
        let kr = kind_rank(loc, effective);
        (fragile_bucket, kr, *idx)
    });
    indexed.into_iter().map(|(_, l)| l).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_unique_role_above_css_and_ambiguous() {
        let mut cands = vec![
            CandidateLocator {
                locator: Locator::css("div > form > div > div > span > button.css-1a2b3c4"),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::text("Login", false),
                match_count: 3,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::role("button", Some("Sign in".into()), true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::css("#submit"),
                match_count: 1,
                fragile_reasons: vec![],
            },
        ];
        rank_candidates(&mut cands, &DEFAULT_LOCATOR_ORDER);
        assert_eq!(cands[0].locator.kind, "role");
        assert_eq!(cands[1].locator.kind, "css");
        assert_eq!(cands[1].locator.value_str(), Some("#submit"));
        assert_eq!(cands[2].locator.kind, "css");
        assert!(!cands[2].fragile_reasons.is_empty());
        assert_eq!(cands[3].locator.kind, "text");
    }

    #[test]
    fn flags_fragile_css_and_xpath() {
        assert!(fragile_reasons(&Locator::css(".css-9f8e7d"))
            .contains(&FragileReason::GeneratedClassHash));
        assert!(fragile_reasons(&Locator::css("a > b > c > d > e > f"))
            .contains(&FragileReason::DeepCssChain));
        assert!(
            fragile_reasons(&Locator::css("#mat-input-4821")).contains(&FragileReason::DynamicId)
        );
        assert!(fragile_reasons(&Locator::xpath("//div[2]/button[1]"))
            .contains(&FragileReason::IndexedXpath));
        assert!(fragile_reasons(&Locator::role("button", Some("Save".into()), true)).is_empty());
    }
}
