//! YAML codec for workspace files (ADR-0010): `serde-saphyr`, block style, 2-space indent, LF.
use crate::error::StoreError;
use serde::{de::DeserializeOwned, Serialize};
use serde_saphyr::ser_options;

const BOM: &str = "\u{feff}";

/// Serialize to canonical YAML. A failure here is a bug in the value (e.g. a non-string map key),
/// not a file problem, so it maps to `InvalidArgument`.
pub fn to_yaml<T: Serialize>(value: &T) -> Result<String, StoreError> {
    let options = ser_options! { indent_step: 2, no_lang_directive: true };
    serde_saphyr::to_string_with_options(value, options)
        .map_err(|e| StoreError::InvalidArgument(format!("cannot serialize YAML: {e}")))
}

/// Parse YAML text read from `path` (workspace-relative, used only in errors). Strips a leading BOM.
pub fn from_yaml<T: DeserializeOwned>(path: &str, text: &str) -> Result<T, StoreError> {
    let text = text.strip_prefix(BOM).unwrap_or(text);
    serde_saphyr::from_str(text).map_err(|e| {
        let loc = e.location();
        StoreError::Parse {
            path: path.to_owned(),
            line: loc.map(|l| l.line() as u32),
            column: loc.map(|l| l.column() as u32),
            message: e.to_string(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_core::Workspace;

    #[test]
    fn bom_is_stripped() {
        let w: Workspace = from_yaml(
            "m.yml",
            "\u{feff}schemaVersion: 1\nid: 01JF3Q8Y2K7M5N9R4T6V8W0XZB\nname: Demo\n",
        )
        .unwrap();
        assert_eq!(w.name, "Demo");
    }

    #[test]
    fn parse_error_has_line_and_column() {
        let err =
            from_yaml::<Workspace>("m.yml", "schemaVersion: 1\nname: [unclosed\n").unwrap_err();
        let StoreError::Parse {
            path,
            line,
            column,
            message,
        } = err
        else {
            panic!("not a Parse error");
        };
        assert_eq!(path, "m.yml");
        assert_eq!((line, column), (Some(2), Some(7)), "{message}");
        assert!(message.contains("line"), "{message}");
    }
}
