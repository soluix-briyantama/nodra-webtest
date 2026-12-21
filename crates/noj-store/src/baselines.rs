//! Visual diff baseline PNG storage (`<workspace>/baselines/<name>.png`, E03-S06).
use base64::Engine as _;
use noj_core::visual::{validate_baseline_name, validate_png_bytes};
use noj_core::FileSystem;

use crate::atomic::atomic_write;
use crate::error::StoreError;
use crate::path::WorkspaceRoot;

pub const BASELINES_DIR: &str = "baselines";

fn baseline_rel_path(name: &str) -> Result<String, StoreError> {
    validate_baseline_name(name).map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
    Ok(format!("{BASELINES_DIR}/{name}.png"))
}

pub fn read_baseline(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    name: &str,
) -> Result<Option<Vec<u8>>, StoreError> {
    let rel = baseline_rel_path(name)?;
    let wp = root.resolve(&rel)?;
    match fs.read(wp.abs()) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(StoreError::io(wp.abs().to_path_buf(), e)),
    }
}

pub fn save_baseline(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    name: &str,
    png_base64: &str,
) -> Result<String, StoreError> {
    let rel = baseline_rel_path(name)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png_base64.trim())
        .map_err(|e| StoreError::InvalidArgument(format!("invalid base64 PNG: {e}")))?;
    validate_png_bytes(&bytes).map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
    let wp = root.resolve(&rel)?;
    atomic_write(fs, wp.abs(), &bytes)?;
    Ok(rel)
}

pub fn list_baselines(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
) -> Result<Vec<String>, StoreError> {
    let dir = root.canonical().join(BASELINES_DIR);
    if !fs.is_dir(&dir) {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs
        .read_dir(&dir)
        .map_err(|e| StoreError::io(dir.clone(), e))?
    {
        if !entry.is_dir {
            if let Some(stem) = entry.name.strip_suffix(".png") {
                if validate_baseline_name(stem).is_ok() {
                    names.push(stem.to_owned());
                }
            }
        }
    }
    names.sort();
    Ok(names)
}

pub fn delete_baseline(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    name: &str,
) -> Result<(), StoreError> {
    let rel = baseline_rel_path(name)?;
    let wp = root.resolve(&rel)?;
    match fs.remove_file(wp.abs()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(StoreError::io(wp.abs().to_path_buf(), e)),
    }
}
