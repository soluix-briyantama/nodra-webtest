//! Local deterministic locator self-healing similarity scorer (E12).
//! Zero network calls, zero ML/LLM dependencies — pure weighted heuristics over a DOM snapshot.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::import::locator_value;
use crate::testcase::Locator;

/// Lightweight interactive DOM node captured on `ElementNotFound`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DomNodeSnapshot {
    pub tag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearby_test_id: Option<String>,
    #[serde(default)]
    pub css: String,
    #[serde(default)]
    pub xpath: String,
}

/// A deterministic local healing proposal presented to the user for explicit approval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct HealCandidate {
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub locator: Locator,
    pub confidence: u8,
    pub reasons: Vec<String>,
}

const MIN_CONFIDENCE: u8 = 25;

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn bigrams(s: &str) -> BTreeSet<(char, char)> {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 2 {
        return BTreeSet::new();
    }
    chars.windows(2).map(|w| (w[0], w[1])).collect()
}

/// Sørensen–Dice coefficient over character bigrams, returning `0.0..=1.0`.
fn dice_similarity(a: &str, b: &str) -> f64 {
    let na = norm(a);
    let nb = norm(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let ba = bigrams(&na);
    let bb = bigrams(&nb);
    if ba.is_empty() || bb.is_empty() {
        return if na.contains(&nb) || nb.contains(&na) {
            0.5
        } else {
            0.0
        };
    }
    let inter = ba.intersection(&bb).count() as f64;
    (2.0 * inter) / ((ba.len() + bb.len()) as f64)
}

fn str_field<'a>(loc: &'a Locator, key: &str) -> Option<&'a str> {
    loc.extra
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn best_locator_for_node(node: &DomNodeSnapshot) -> Option<Locator> {
    if let Some(tid) = node.test_id.as_deref().filter(|s| !s.is_empty()) {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(tid.to_owned()));
        return Some(Locator {
            kind: "testid".into(),
            extra,
        });
    }
    if let (Some(role), Some(name)) = (
        node.role.as_deref().filter(|s| !s.is_empty()),
        node.name.as_deref().filter(|s| !s.is_empty()),
    ) {
        let mut extra = Map::new();
        extra.insert("role".into(), Value::String(role.to_owned()));
        extra.insert("name".into(), Value::String(name.to_owned()));
        extra.insert("exact".into(), Value::Bool(true));
        return Some(Locator {
            kind: "role".into(),
            extra,
        });
    }
    if let Some(label) = node.label.as_deref().filter(|s| !s.is_empty()) {
        let mut extra = Map::new();
        extra.insert("text".into(), Value::String(label.to_owned()));
        return Some(Locator {
            kind: "label".into(),
            extra,
        });
    }
    if let Some(ph) = node.placeholder.as_deref().filter(|s| !s.is_empty()) {
        let mut extra = Map::new();
        extra.insert("text".into(), Value::String(ph.to_owned()));
        return Some(Locator {
            kind: "placeholder".into(),
            extra,
        });
    }
    if !node.css.is_empty() {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(node.css.clone()));
        return Some(Locator {
            kind: "css".into(),
            extra,
        });
    }
    if !node.xpath.is_empty() {
        let mut extra = Map::new();
        extra.insert("value".into(), Value::String(node.xpath.clone()));
        return Some(Locator {
            kind: "xpath".into(),
            extra,
        });
    }
    None
}

fn extract_hints(failed_locators: &[Locator]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut roles = Vec::new();
    let mut texts = Vec::new();
    let mut test_ids = Vec::new();
    for loc in failed_locators {
        match loc.kind.as_str() {
            "role" => {
                if let Some(r) = str_field(loc, "role") {
                    roles.push(r.to_owned());
                }
                if let Some(n) = str_field(loc, "name") {
                    texts.push(n.to_owned());
                }
            }
            "testid" => {
                if let Some(v) = str_field(loc, "value") {
                    test_ids.push(v.to_owned());
                    texts.push(v.replace(['-', '_'], " "));
                }
            }
            "label" | "placeholder" | "text" => {
                if let Some(t) = str_field(loc, "text").or_else(|| str_field(loc, "value")) {
                    texts.push(t.to_owned());
                }
            }
            "css" => {
                if let Some(sel) = locator_value(loc) {
                    if let Some(id) = sel.strip_prefix('#') {
                        test_ids.push(id.to_owned());
                        texts.push(id.replace(['-', '_'], " "));
                    }
                }
            }
            _ => {}
        }
    }
    (roles, texts, test_ids)
}

/// Scores DOM snapshot nodes against failed locators using deterministic local heuristics.
/// Returns at most `limit` candidates with confidence >= 25, sorted deterministically.
pub fn score_candidates(
    failed_locators: &[Locator],
    snapshot: &[DomNodeSnapshot],
    limit: usize,
) -> Vec<HealCandidate> {
    if failed_locators.is_empty() || snapshot.is_empty() || limit == 0 {
        return Vec::new();
    }
    let (want_roles, want_texts, want_test_ids) = extract_hints(failed_locators);
    let mut scored: Vec<(HealCandidate, String)> = Vec::new();
    let mut seen_canonical = BTreeSet::new();

    for node in snapshot {
        let Some(locator) = best_locator_for_node(node) else {
            continue;
        };
        let canonical = serde_json::to_string(&locator).unwrap_or_default();
        if !seen_canonical.insert(canonical.clone()) {
            continue;
        }

        let mut score: f64 = 0.0;
        let mut reasons = Vec::new();

        // 1. Role + accessible name match (up to 45 points).
        let role_matched = node.role.as_deref().is_some_and(|nr| {
            let nnr = norm(nr);
            want_roles.iter().any(|wr| norm(wr) == nnr)
        });
        let name_sim = node
            .name
            .as_deref()
            .map(|nm| {
                want_texts
                    .iter()
                    .map(|wt| dice_similarity(wt, nm))
                    .fold(0.0_f64, f64::max)
            })
            .unwrap_or(0.0);
        if role_matched {
            let pts = 20.0 + 25.0 * name_sim;
            score += pts;
            if name_sim > 0.4 {
                reasons.push(format!(
                    "role '{}' and name similarity {:.0}%",
                    node.role.as_deref().unwrap_or(""),
                    name_sim * 100.0
                ));
            } else {
                reasons.push(format!(
                    "matching role '{}'",
                    node.role.as_deref().unwrap_or("")
                ));
            }
        } else if name_sim > 0.5 {
            score += 25.0 * name_sim;
            reasons.push(format!(
                "accessible name similarity {:.0}%",
                name_sim * 100.0
            ));
        }

        // 2. Text / label / placeholder Dice similarity (up to 35 points).
        let node_texts = [
            node.text.as_deref(),
            node.label.as_deref(),
            node.placeholder.as_deref(),
        ];
        let mut best_text_sim = 0.0_f64;
        for nt in node_texts.into_iter().flatten() {
            for wt in &want_texts {
                best_text_sim = best_text_sim.max(dice_similarity(wt, nt));
            }
        }
        if best_text_sim > 0.2 {
            score += 35.0 * best_text_sim;
            reasons.push(format!(
                "text/label similarity {:.0}%",
                best_text_sim * 100.0
            ));
        }

        // 3. test_id / nearby_test_id similarity (up to 20 points).
        let mut best_tid_sim = 0.0_f64;
        for tid in [node.test_id.as_deref(), node.nearby_test_id.as_deref()]
            .into_iter()
            .flatten()
        {
            for wt in &want_test_ids {
                best_tid_sim = best_tid_sim.max(dice_similarity(wt, tid));
            }
        }
        if best_tid_sim > 0.25 {
            score += 20.0 * best_tid_sim;
            reasons.push(format!("test-id similarity {:.0}%", best_tid_sim * 100.0));
        }

        let confidence = score.round().clamp(0.0, 100.0) as u8;
        if confidence >= MIN_CONFIDENCE {
            scored.push((
                HealCandidate {
                    locator,
                    confidence,
                    reasons,
                },
                canonical,
            ));
        }
    }

    scored.sort_by(|(a, ca), (b, cb)| {
        b.confidence
            .cmp(&a.confidence)
            .then_with(|| a.locator.kind.cmp(&b.locator.kind))
            .then_with(|| ca.cmp(cb))
    });
    scored.truncate(limit);
    scored.into_iter().map(|(c, _)| c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn loc(v: Value) -> Locator {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn ranks_best_matching_node_deterministically() {
        let failed = vec![
            loc(json!({"kind": "testid", "value": "login-submit"})),
            loc(json!({"kind": "role", "role": "button", "name": "Sign In"})),
        ];
        let snap = vec![
            DomNodeSnapshot {
                tag: "button".into(),
                role: Some("button".into()),
                name: Some("Cancel".into()),
                text: Some("Cancel".into()),
                css: "button.cancel".into(),
                ..Default::default()
            },
            DomNodeSnapshot {
                tag: "button".into(),
                role: Some("button".into()),
                name: Some("Sign In Now".into()),
                text: Some("Sign In Now".into()),
                test_id: Some("login-submit-v2".into()),
                css: "button.primary".into(),
                ..Default::default()
            },
        ];
        let c1 = score_candidates(&failed, &snap, 5);
        let c2 = score_candidates(&failed, &snap, 5);
        assert_eq!(c1, c2);
        assert!(!c1.is_empty());
        assert_eq!(c1[0].locator.kind, "testid");
        assert_eq!(
            c1[0].locator.extra.get("value").and_then(Value::as_str),
            Some("login-submit-v2")
        );
        assert!(c1[0].confidence >= 70);
    }

    #[test]
    fn filters_unrelated_nodes_below_threshold() {
        let failed = vec![loc(json!({"kind": "testid", "value": "checkout-pay"}))];
        let snap = vec![DomNodeSnapshot {
            tag: "a".into(),
            role: Some("link".into()),
            name: Some("Privacy Policy".into()),
            text: Some("Privacy Policy".into()),
            css: "a.footer".into(),
            ..Default::default()
        }];
        assert!(score_candidates(&failed, &snap, 5).is_empty());
    }
}
