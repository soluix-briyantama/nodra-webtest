//! Workspace-confined CSV/JSON data file loader (E08-S06).
use noj_core::{parse_csv, parse_json_rows, DataRow, FileSystem};

use crate::error::StoreError;
use crate::path::WorkspaceRoot;

pub fn load_data_file(
    root: &WorkspaceRoot,
    fs: &dyn FileSystem,
    rel_path: &str,
) -> Result<Vec<DataRow>, StoreError> {
    let wp = root.resolve(rel_path)?;
    let abs = wp.abs().to_path_buf();
    let bytes = fs.read(&abs).map_err(|e| StoreError::io(&abs, e))?;
    let text = String::from_utf8(bytes).map_err(|_| StoreError::Corrupt {
        path: abs.clone(),
        message: "data file is not valid UTF-8".into(),
    })?;
    let lower = wp.rel().to_ascii_lowercase();
    if lower.ends_with(".csv") {
        parse_csv(&text).map_err(|e| StoreError::InvalidArgument(e.to_string()))
    } else if lower.ends_with(".json") {
        parse_json_rows(&text).map_err(|e| StoreError::InvalidArgument(e.to_string()))
    } else {
        Err(StoreError::InvalidArgument(format!(
            "unsupported data file extension '{}'; expected .csv or .json",
            wp.rel()
        )))
    }
}
