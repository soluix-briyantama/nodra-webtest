//! Page agent injected into the isolated world `noj-agent` of every document.
//!
//! The script defines `globalThis.__tl`. Every function returns a JSON-serializable
//! value (async ones a promise). Errors are values, never thrown:
//! `{error: "detached"}` (stale or unknown element id), `{error: "<message>"}` otherwise.
//! Element ids (`e1`, `e2`, ...) live in a per-document map; a new document starts empty.
//!
//! | function | result |
//! |---|---|
//! | `config` | object; set `config.testIdAttribute` (default `data-testid`) before `query` |
//! | `query(locator)` | `{count, id}`; locator = `{kind, ...fields}` (testid/role/label/text/placeholder/css/xpath); `id` = first match or `null`; `{error}` for an unknown kind or bad selector |
//! | `waitActionable(id, need, timeoutMs)` | promise of `{ok:true}`, `{ok:false, reason}` (`"not visible"`, `"not enabled"`, `"moving"`) at the timeout, or `{error:"detached"}`; `need = {visible, enabled}`; stable (same box on two frames) is always required |
//! | `describe(id)` | `{visible, enabled, checked, text, value}` (`checked`/`value` are `null` when not applicable) |
//! | `attribute(id, name)` | `{value}` (`null` when absent) |
//! | `domSnippet(id)` | `{html}` (outerHTML, at most 2000 chars) |
//! | `center(id)` | scrolls into view, then `{x, y, tx, ty}`: frame-local viewport point and the same point in the top-level viewport (same-origin frame offsets added) |
//! | `hitTest(id, x, y)` | `{hit: bool}`; `x`, `y` frame-local; true when the topmost element is the element or a descendant (looks through open shadow roots) |
//! | `setChecked(id, checked)` | `{ok:true}` or `{error:"not checkable"}` |
//! | `selectOption(id, valueOrLabel)` | `{ok:true}` (value match first, then label) or `{error:"option not found"}` |
//! | `clear(id)` | `{ok:true}` |
//! | `focus(id)` | `{ok:true}` |
//!
//! The agent registers no event listeners and never evaluates page-provided strings.

/// JavaScript source of the agent.
pub const SOURCE: &str = include_str!("agent.js");

#[cfg(test)]
mod tests {
    use super::SOURCE;

    #[test]
    fn source_defines_every_function() {
        assert!(!SOURCE.is_empty());
        for name in [
            "query",
            "waitActionable",
            "describe",
            "attribute",
            "domSnippet",
            "center",
            "hitTest",
            "setChecked",
            "selectOption",
            "clear",
            "focus",
            "testIdAttribute",
        ] {
            assert!(SOURCE.contains(name), "missing {name}");
        }
    }
}
