//! Data-driven test input parsers (CSV & JSON; E08-S06).
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRow {
    /// 1-based row index.
    pub index: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DataError {
    #[error("data file is empty")]
    Empty,
    #[error("invalid header: {0}")]
    InvalidHeader(String),
    #[error("duplicate header column: {0}")]
    DuplicateHeader(String),
    #[error("invalid data format: {0}")]
    InvalidFormat(String),
}

fn infer_label(values: &BTreeMap<String, String>) -> Option<String> {
    for key in ["label", "scenario", "name"] {
        if let Some(v) = values.get(key) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Minimal RFC 4180 CSV parser (quoted fields, `""` escapes, CRLF/LF, UTF-8 BOM strip).
pub fn parse_csv(text: &str) -> Result<Vec<DataRow>, DataError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let raw_rows = parse_csv_records(text)?;
    let mut non_empty = raw_rows
        .into_iter()
        .filter(|r| !(r.len() == 1 && r[0].trim().is_empty()));
    let Some(header_row) = non_empty.next() else {
        return Err(DataError::Empty);
    };
    let mut headers = Vec::with_capacity(header_row.len());
    let mut seen = BTreeSet::new();
    for h in header_row {
        let name = h.trim().to_owned();
        if name.is_empty() {
            return Err(DataError::InvalidHeader(
                "blank column name in header".to_owned(),
            ));
        }
        if !seen.insert(name.clone()) {
            return Err(DataError::DuplicateHeader(name));
        }
        headers.push(name);
    }

    let mut rows = Vec::new();
    for (idx, record) in non_empty.enumerate() {
        let mut values = BTreeMap::new();
        for (col_idx, col_name) in headers.iter().enumerate() {
            let val = record.get(col_idx).cloned().unwrap_or_default();
            values.insert(col_name.clone(), val);
        }
        let label = infer_label(&values);
        rows.push(DataRow {
            index: (idx + 1) as u32,
            label,
            values,
        });
    }
    if rows.is_empty() {
        return Err(DataError::Empty);
    }
    Ok(rows)
}

fn parse_csv_records(text: &str) -> Result<Vec<Vec<String>>, DataError> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current_field.push(c);
            }
        } else {
            match c {
                '"' if current_field.is_empty() => {
                    in_quotes = true;
                }
                ',' => {
                    current_row.push(std::mem::take(&mut current_field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut current_field));
                    records.push(std::mem::take(&mut current_row));
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut current_field));
                    records.push(std::mem::take(&mut current_row));
                }
                other => current_field.push(other),
            }
        }
    }

    if in_quotes {
        return Err(DataError::InvalidFormat("unclosed quoted field".to_owned()));
    }
    if !current_field.is_empty() || !current_row.is_empty() {
        current_row.push(current_field);
        records.push(current_row);
    }
    Ok(records)
}

/// Parses a JSON array of flat objects into `DataRow`s.
pub fn parse_json_rows(text: &str) -> Result<Vec<DataRow>, DataError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let val: serde_json::Value =
        serde_json::from_str(text).map_err(|e| DataError::InvalidFormat(e.to_string()))?;
    let Some(arr) = val.as_array() else {
        return Err(DataError::InvalidFormat(
            "JSON data must be an array of objects".to_owned(),
        ));
    };
    if arr.is_empty() {
        return Err(DataError::Empty);
    }
    let mut rows = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err(DataError::InvalidFormat(format!(
                "row {} must be a JSON object",
                idx + 1
            )));
        };
        let mut values = BTreeMap::new();
        for (k, v) in obj {
            let s = match v {
                serde_json::Value::Null => String::new(),
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Bool(b) => b.to_string(),
                serde_json::Value::Number(n) => n.to_string(),
                other => {
                    return Err(DataError::InvalidFormat(format!(
                        "row {} key '{k}' must be a scalar value, got {other}",
                        idx + 1
                    )));
                }
            };
            values.insert(k.clone(), s);
        }
        let label = infer_label(&values);
        rows.push(DataRow {
            index: (idx + 1) as u32,
            label,
            values,
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_basic_quoted_and_bom() {
        let input = "\u{feff}label,user,note\r\nAdmin,\"alice, jr\",\"says \"\"hi\"\"\"\r\nCashier,bob,ok\n";
        let rows = parse_csv(input).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].index, 1);
        assert_eq!(rows[0].label.as_deref(), Some("Admin"));
        assert_eq!(rows[0].values["user"], "alice, jr");
        assert_eq!(rows[0].values["note"], "says \"hi\"");
        assert_eq!(rows[1].index, 2);
        assert_eq!(rows[1].label.as_deref(), Some("Cashier"));
    }

    #[test]
    fn csv_errors() {
        assert_eq!(parse_csv(""), Err(DataError::Empty));
        assert_eq!(parse_csv("a,b\n"), Err(DataError::Empty));
        assert!(matches!(
            parse_csv("a,a\n1,2\n"),
            Err(DataError::DuplicateHeader(_))
        ));
        assert!(matches!(
            parse_csv("a,\n1,2\n"),
            Err(DataError::InvalidHeader(_))
        ));
        assert!(matches!(
            parse_csv("a\n\"unclosed"),
            Err(DataError::InvalidFormat(_))
        ));
    }

    #[test]
    fn json_rows_parse_and_reject_invalid() {
        let rows = parse_json_rows(r#"[{"scenario":"S1","amount":150,"active":true,"note":null}]"#)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label.as_deref(), Some("S1"));
        assert_eq!(rows[0].values["amount"], "150");
        assert_eq!(rows[0].values["active"], "true");
        assert_eq!(rows[0].values["note"], "");

        assert_eq!(parse_json_rows("[]"), Err(DataError::Empty));
        assert!(matches!(
            parse_json_rows("{}"),
            Err(DataError::InvalidFormat(_))
        ));
        assert!(matches!(
            parse_json_rows("[1]"),
            Err(DataError::InvalidFormat(_))
        ));
        assert!(matches!(
            parse_json_rows(r#"[{"a":[1,2]}]"#),
            Err(DataError::InvalidFormat(_))
        ));
    }
}
