//! Placeholder scanning and resolution (`{{name}}`) with full R7.2 precedence and dynamic vars.
use crate::time::format_utc_millis;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Trimmed placeholder names in `s`, in order. An unclosed `{{` is literal.
pub fn placeholders(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        match after.find("}}") {
            Some(j) => {
                out.push(after[..j].trim());
                rest = &after[j + 2..];
            }
            None => break,
        }
    }
    out
}

/// Variable sources, highest precedence first (R7.2):
/// CLI overrides > run (`storeValue`) > data row > params > env secrets > env vars > workspace secrets > workspace vars.
pub struct VarScope<'a> {
    pub overrides: &'a BTreeMap<String, String>,
    pub run: &'a BTreeMap<String, String>,
    pub data_row: &'a BTreeMap<String, String>,
    pub params: &'a BTreeMap<String, String>,
    pub env_secrets: &'a BTreeMap<String, String>,
    pub env_vars: &'a BTreeMap<String, String>,
    pub workspace_secrets: &'a BTreeMap<String, String>,
    pub workspace: &'a BTreeMap<String, String>,
}

impl<'a> VarScope<'a> {
    pub fn empty_map() -> &'static BTreeMap<String, String> {
        static EMPTY: LazyLock<BTreeMap<String, String>> = LazyLock::new(BTreeMap::new);
        &EMPTY
    }

    pub fn lookup(&self, name: &str) -> Option<&'a str> {
        self.overrides
            .get(name)
            .or_else(|| self.run.get(name))
            .or_else(|| self.data_row.get(name))
            .or_else(|| self.params.get(name))
            .or_else(|| self.env_secrets.get(name))
            .or_else(|| self.env_vars.get(name))
            .or_else(|| self.workspace_secrets.get(name))
            .or_else(|| self.workspace.get(name))
            .map(String::as_str)
    }
}

/// Pure deterministic context for `$` dynamic variables (`$uuid`, `$timestamp`, `$nowIso`, `$randomInt`, `$randomEmail`).
#[derive(Debug, Clone)]
pub struct DynamicCtx {
    pub now_utc_millis: i64,
    pub seed: u64,
    pub counter: u64,
}

impl DynamicCtx {
    pub fn new(now_utc_millis: i64, seed: u64) -> Self {
        Self {
            now_utc_millis,
            seed,
            counter: 0,
        }
    }

    fn next_u64(&mut self) -> u64 {
        // splitmix64 — pure, deterministic, zero external dependencies
        let mut z = self
            .seed
            .wrapping_add(self.counter.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        self.counter = self.counter.wrapping_add(1);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn resolve(&mut self, name: &str) -> Result<String, VarError> {
        match name {
            "$uuid" => {
                let hi = self.next_u64();
                let lo = self.next_u64();
                let mut bytes = [0u8; 16];
                bytes[..8].copy_from_slice(&hi.to_be_bytes());
                bytes[8..].copy_from_slice(&lo.to_be_bytes());
                // RFC 4122 version 4, variant 10xx
                bytes[6] = (bytes[6] & 0x0f) | 0x40;
                bytes[8] = (bytes[8] & 0x3f) | 0x80;
                Ok(format!(
                    "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                    bytes[0], bytes[1], bytes[2], bytes[3],
                    bytes[4], bytes[5],
                    bytes[6], bytes[7],
                    bytes[8], bytes[9],
                    bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
                ))
            }
            "$timestamp" => Ok((self.now_utc_millis / 1000).to_string()),
            "$nowIso" => Ok(format_utc_millis(self.now_utc_millis)),
            "$randomInt" => Ok((self.next_u64() % 1_000_000).to_string()),
            "$randomEmail" => {
                let hex = self.next_u64() & 0xffff_ffff;
                Ok(format!("user_{hex:08x}@example.test"))
            }
            other => Err(VarError::Dynamic(other.to_owned())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VarError {
    Unknown(String),
    /// Unknown or unavailable `$name` dynamic variable.
    Dynamic(String),
}

/// Single pass without dynamic variable support (`$` names return `VarError::Dynamic`).
pub fn resolve_text(s: &str, scope: &VarScope<'_>) -> Result<String, VarError> {
    resolve_text_inner(s, scope, None)
}

/// Single pass with deterministic `$` dynamic variable support.
pub fn resolve_text_with_dynamic(
    s: &str,
    scope: &VarScope<'_>,
    dyn_ctx: &mut DynamicCtx,
) -> Result<String, VarError> {
    resolve_text_inner(s, scope, Some(dyn_ctx))
}

fn resolve_text_inner(
    s: &str,
    scope: &VarScope<'_>,
    mut dyn_ctx: Option<&mut DynamicCtx>,
) -> Result<String, VarError> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        let Some(j) = after.find("}}") else { break };
        let name = after[..j].trim();
        out.push_str(&rest[..i]);
        if name.starts_with('$') {
            match dyn_ctx.as_deref_mut() {
                Some(ctx) => out.push_str(&ctx.resolve(name)?),
                None => return Err(VarError::Dynamic(name.to_owned())),
            }
        } else {
            let v = scope
                .lookup(name)
                .ok_or_else(|| VarError::Unknown(name.to_owned()))?;
            out.push_str(v);
        }
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Resolves string leaves only (without dynamic vars).
pub fn resolve_json(v: &Value, scope: &VarScope<'_>) -> Result<Value, VarError> {
    resolve_json_inner(v, scope, None)
}

/// Resolves string leaves with deterministic `$` dynamic variable support.
pub fn resolve_json_with_dynamic(
    v: &Value,
    scope: &VarScope<'_>,
    dyn_ctx: &mut DynamicCtx,
) -> Result<Value, VarError> {
    resolve_json_inner(v, scope, Some(dyn_ctx))
}

fn resolve_json_inner(
    v: &Value,
    scope: &VarScope<'_>,
    mut dyn_ctx: Option<&mut DynamicCtx>,
) -> Result<Value, VarError> {
    Ok(match v {
        Value::String(s) => Value::String(resolve_text_inner(s, scope, dyn_ctx)?),
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for x in a {
                out.push(resolve_json_inner(x, scope, dyn_ctx.as_deref_mut())?);
            }
            Value::Array(out)
        }
        Value::Object(m) => {
            let mut out = serde_json::Map::with_capacity(m.len());
            for (k, x) in m {
                out.insert(
                    k.clone(),
                    resolve_json_inner(x, scope, dyn_ctx.as_deref_mut())?,
                );
            }
            Value::Object(out)
        }
        other => other.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(p: &[(&str, &str)]) -> BTreeMap<String, String> {
        p.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn scanner() {
        assert_eq!(placeholders("a {{ x }} {{y}} {{z"), ["x", "y"]);
    }

    #[test]
    fn precedence_all_eight_layers() {
        let ov = m(&[("a", "ov")]);
        let run = m(&[("a", "run"), ("b", "run")]);
        let row = m(&[("a", "row"), ("b", "row"), ("c", "row")]);
        let par = m(&[("a", "par"), ("b", "par"), ("c", "par"), ("d", "par")]);
        let esec = m(&[("d", "esec"), ("e", "esec")]);
        let evar = m(&[("e", "evar"), ("f", "evar")]);
        let wsec = m(&[("f", "wsec"), ("g", "wsec")]);
        let wvar = m(&[("g", "wvar"), ("h", "wvar")]);
        let s = VarScope {
            overrides: &ov,
            run: &run,
            data_row: &row,
            params: &par,
            env_secrets: &esec,
            env_vars: &evar,
            workspace_secrets: &wsec,
            workspace: &wvar,
        };
        assert_eq!(
            resolve_text("{{a}}|{{b}}|{{c}}|{{d}}|{{e}}|{{f}}|{{g}}|{{h}}", &s).unwrap(),
            "ov|run|row|par|esec|evar|wsec|wvar"
        );
    }

    #[test]
    fn dynamic_vars_are_deterministic_and_formatted() {
        let e = VarScope::empty_map();
        let s = VarScope {
            overrides: e,
            run: e,
            data_row: e,
            params: e,
            env_secrets: e,
            env_vars: e,
            workspace_secrets: e,
            workspace: e,
        };
        let mut c1 = DynamicCtx::new(1_700_000_000_123, 42);
        let mut c2 = DynamicCtx::new(1_700_000_000_123, 42);
        let tpl = "{{$uuid}}|{{$timestamp}}|{{$nowIso}}|{{$randomInt}}|{{$randomEmail}}";
        let r1 = resolve_text_with_dynamic(tpl, &s, &mut c1).unwrap();
        let r2 = resolve_text_with_dynamic(tpl, &s, &mut c2).unwrap();
        assert_eq!(r1, r2);
        let parts: Vec<&str> = r1.split('|').collect();
        assert_eq!(parts[0].len(), 36);
        assert_eq!(&parts[0][14..15], "4");
        assert_eq!(parts[1], "1700000000");
        assert_eq!(parts[2], "2023-11-14T22:13:20.123Z");
        assert!(parts[3].parse::<u64>().unwrap() < 1_000_000);
        assert!(parts[4].starts_with("user_") && parts[4].ends_with("@example.test"));
        assert_eq!(
            resolve_text_with_dynamic("{{$nope}}", &s, &mut c1),
            Err(VarError::Dynamic("$nope".into()))
        );
    }

    #[test]
    fn errors_literals_and_no_reexpansion() {
        let e = VarScope::empty_map();
        let r = m(&[("a", "{{b}}"), ("b", "B")]);
        let s = VarScope {
            overrides: e,
            run: &r,
            data_row: e,
            params: e,
            env_secrets: e,
            env_vars: e,
            workspace_secrets: e,
            workspace: e,
        };
        assert_eq!(resolve_text("{{a}}", &s).unwrap(), "{{b}}");
        assert_eq!(resolve_text("x {{a", &s).unwrap(), "x {{a");
        assert_eq!(
            resolve_text("{{nope}}", &s),
            Err(VarError::Unknown("nope".into()))
        );
        assert_eq!(
            resolve_text("{{$now}}", &s),
            Err(VarError::Dynamic("$now".into()))
        );
    }

    #[test]
    fn json_leaves_only() {
        let e = VarScope::empty_map();
        let r = m(&[("a", "1")]);
        let s = VarScope {
            overrides: e,
            run: &r,
            data_row: e,
            params: e,
            env_secrets: e,
            env_vars: e,
            workspace_secrets: e,
            workspace: e,
        };
        let v = serde_json::json!({"k": "v{{a}}", "n": 2, "arr": ["{{a}}"]});
        assert_eq!(
            resolve_json(&v, &s).unwrap(),
            serde_json::json!({"k": "v1", "n": 2, "arr": ["1"]})
        );
    }
}
