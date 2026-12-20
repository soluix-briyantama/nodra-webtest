//! Placeholder scanning and resolution (`{{name}}`).
// ponytail: data rows, environments, dynamic variables and secret masking arrive with E08; extend here
use serde_json::Value;
use std::collections::BTreeMap;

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

/// Variable sources, highest precedence first: run, params, secrets, workspace.
pub struct VarScope<'a> {
    pub run: &'a BTreeMap<String, String>,
    pub params: &'a BTreeMap<String, String>,
    pub secrets: &'a BTreeMap<String, String>,
    pub workspace: &'a BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VarError {
    Unknown(String),
    /// A `$name` dynamic variable (not available yet).
    Dynamic(String),
}

/// Single pass: a substituted value is never re-scanned.
pub fn resolve_text(s: &str, scope: &VarScope) -> Result<String, VarError> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        let Some(j) = after.find("}}") else { break };
        let name = after[..j].trim();
        if name.starts_with('$') {
            return Err(VarError::Dynamic(name.to_owned()));
        }
        let v = scope
            .run
            .get(name)
            .or_else(|| scope.params.get(name))
            .or_else(|| scope.secrets.get(name))
            .or_else(|| scope.workspace.get(name))
            .ok_or_else(|| VarError::Unknown(name.to_owned()))?;
        out.push_str(&rest[..i]);
        out.push_str(v);
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Resolves string leaves only.
pub fn resolve_json(v: &Value, scope: &VarScope) -> Result<Value, VarError> {
    Ok(match v {
        Value::String(s) => Value::String(resolve_text(s, scope)?),
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| resolve_json(x, scope))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| Ok((k.clone(), resolve_json(x, scope)?)))
                .collect::<Result<_, _>>()?,
        ),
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
    fn precedence_run_params_workspace() {
        let (r, p, sec, w) = (
            m(&[("a", "r")]),
            m(&[("a", "p"), ("b", "p")]),
            m(&[("a", "s"), ("b", "s"), ("s", "sec")]),
            m(&[("a", "w"), ("b", "w"), ("s", "w"), ("c", "w")]),
        );
        let s = VarScope {
            run: &r,
            params: &p,
            secrets: &sec,
            workspace: &w,
        };
        assert_eq!(
            resolve_text("{{a}}{{b}}{{s}}{{ c }}", &s).unwrap(),
            "rpsecw"
        );
    }

    #[test]
    fn errors_literals_and_no_reexpansion() {
        let (r, p, sec, w) = (m(&[("a", "{{b}}"), ("b", "B")]), m(&[]), m(&[]), m(&[]));
        let s = VarScope {
            run: &r,
            params: &p,
            secrets: &sec,
            workspace: &w,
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
        let (r, p, sec, w) = (m(&[("a", "1")]), m(&[]), m(&[]), m(&[]));
        let s = VarScope {
            run: &r,
            params: &p,
            secrets: &sec,
            workspace: &w,
        };
        let v = serde_json::json!({"k": ["{{a}}", 5, true], "n": null});
        assert_eq!(
            resolve_json(&v, &s).unwrap(),
            serde_json::json!({"k": ["1", 5, true], "n": null})
        );
        assert!(resolve_json(&serde_json::json!(["{{z}}"]), &s).is_err());
    }
}
