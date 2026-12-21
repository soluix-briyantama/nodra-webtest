//! Workspace zip export/import and per-file conflict confirmation (E11-S04, E11-S05).
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use serde::Serialize;
use noj_core::import::ImportReport;
use noj_core::FileSystem;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::atomic::atomic_write;
use crate::elements::save_element;
use crate::error::StoreError;
use crate::ids::new_test_id;
use crate::manifest::MANIFEST_FILE;
use crate::path::WorkspaceRoot;
use crate::yaml::to_yaml;

const EXPORT_DIRS: [&str; 6] = [
    "tests",
    "elements",
    "suites",
    "environments",
    "data",
    "baselines",
];
const MAX_ZIP_FILES: usize = 5_000;
const MAX_ZIP_UNCOMPRESSED_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipExportSummary {
    pub out_path: String,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipPreview {
    pub files: Vec<String>,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipImportSummary {
    pub written: Vec<String>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCommitSummary {
    pub written_tests: Vec<String>,
    pub written_elements: Vec<String>,
    pub skipped: Vec<String>,
}

fn validate_archive_rel(raw: &str) -> Result<String, StoreError> {
    let norm = raw.replace('\\', "/");
    if norm.is_empty()
        || norm.starts_with('/')
        || norm.contains(':')
        || norm.split('/').any(|seg| seg == ".." || seg == ".")
    {
        return Err(StoreError::InvalidPath {
            path: raw.to_owned(),
            reason: "archive entry escapes workspace root",
        });
    }
    if norm == ".noj-test" || norm.starts_with(".noj-test/") {
        return Err(StoreError::InvalidPath {
            path: raw.to_owned(),
            reason: "archive must not contain .noj-test/ state",
        });
    }
    Ok(norm)
}

fn collect_files(root: &Path, dir_rel: &str, out: &mut Vec<String>) -> Result<(), StoreError> {
    let abs = root.join(dir_rel);
    if !abs.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<_> = std::fs::read_dir(&abs)
        .map_err(|e| StoreError::io(abs.clone(), e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| StoreError::io(abs.clone(), e))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let rel = format!("{dir_rel}/{name}");
        let ft = entry
            .file_type()
            .map_err(|e| StoreError::io(entry.path(), e))?;
        if ft.is_dir() {
            collect_files(root, &rel, out)?;
        } else if ft.is_file() {
            out.push(rel);
        }
    }
    Ok(())
}

/// Exports workspace definitions (`noj-test.workspace.yml` + `tests/`, `elements/`, `suites/`,
/// `environments/`, `data/`, `baselines/`) into a `.zip` archive. Never includes `.noj-test/`
/// or secret values.
pub fn export_workspace_zip(
    root: &WorkspaceRoot,
    out_zip: &Path,
) -> Result<ZipExportSummary, StoreError> {
    let mut rel_files = Vec::new();
    if root.canonical().join(MANIFEST_FILE).is_file() {
        rel_files.push(MANIFEST_FILE.to_owned());
    }
    for dir in EXPORT_DIRS {
        collect_files(root.canonical(), dir, &mut rel_files)?;
    }

    if let Some(parent) = out_zip.parent() {
        std::fs::create_dir_all(parent).map_err(|e| StoreError::io(parent.to_path_buf(), e))?;
    }
    let file = File::create(out_zip).map_err(|e| StoreError::io(out_zip.to_path_buf(), e))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    let mut total_bytes = 0u64;
    for rel in &rel_files {
        let wp = root.resolve(rel)?;
        let bytes =
            std::fs::read(wp.abs()).map_err(|e| StoreError::io(wp.abs().to_path_buf(), e))?;
        total_bytes += bytes.len() as u64;
        zip.start_file(rel, opts)
            .map_err(|e| StoreError::InvalidArgument(format!("zip write error: {e}")))?;
        zip.write_all(&bytes)
            .map_err(|e| StoreError::io(out_zip.to_path_buf(), e))?;
    }
    zip.finish()
        .map_err(|e| StoreError::InvalidArgument(format!("zip finish error: {e}")))?;

    Ok(ZipExportSummary {
        out_path: out_zip.to_string_lossy().into_owned(),
        file_count: rel_files.len(),
        total_bytes,
    })
}

/// Returns every relative path in `rel_paths` that already exists on disk under `root`.
pub fn detect_conflicts(root: &WorkspaceRoot, rel_paths: &[String]) -> Vec<String> {
    rel_paths
        .iter()
        .filter(|rel| root.resolve(rel).is_ok_and(|wp| wp.abs().exists()))
        .cloned()
        .collect()
}

/// Validates a workspace `.zip` archive (rejecting zip-slip, `.noj-test/`, >100 MiB, >5,000 files)
/// and returns its file list plus any conflicting paths already on disk.
pub fn preview_workspace_zip(
    root: &WorkspaceRoot,
    zip_path: &Path,
) -> Result<ZipPreview, StoreError> {
    let file = File::open(zip_path).map_err(|e| StoreError::io(zip_path.to_path_buf(), e))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| StoreError::InvalidArgument(format!("invalid zip archive: {e}")))?;

    if archive.len() > MAX_ZIP_FILES {
        return Err(StoreError::InvalidArgument(format!(
            "zip archive contains {} entries (max {MAX_ZIP_FILES})",
            archive.len()
        )));
    }

    let mut files = Vec::new();
    let mut total_uncompressed = 0u64;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| StoreError::InvalidArgument(format!("corrupt zip entry: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry
            .name()
            .map_err(|e| StoreError::InvalidArgument(format!("invalid zip entry name: {e}")))?;
        let rel = validate_archive_rel(&entry_name)?;
        total_uncompressed = total_uncompressed.saturating_add(entry.size());
        if total_uncompressed > MAX_ZIP_UNCOMPRESSED_BYTES {
            return Err(StoreError::InvalidArgument(
                "zip uncompressed size exceeds 100 MiB limit".into(),
            ));
        }
        files.push(rel);
    }
    let conflicts = detect_conflicts(root, &files);
    Ok(ZipPreview { files, conflicts })
}

/// Imports a validated workspace `.zip` archive, writing non-conflicting files and only those
/// conflicting files explicitly approved in `overwrite`.
pub fn import_workspace_zip(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    zip_path: &Path,
    overwrite: &BTreeMap<String, bool>,
) -> Result<ZipImportSummary, StoreError> {
    let _preview = preview_workspace_zip(root, zip_path)?;
    let file = File::open(zip_path).map_err(|e| StoreError::io(zip_path.to_path_buf(), e))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| StoreError::InvalidArgument(format!("invalid zip archive: {e}")))?;

    let mut written = Vec::new();
    let mut skipped = Vec::new();
    let mut total_read = 0u64;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| StoreError::InvalidArgument(format!("corrupt zip entry: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry
            .name()
            .map_err(|e| StoreError::InvalidArgument(format!("invalid zip entry name: {e}")))?;
        let rel = validate_archive_rel(&entry_name)?;
        let wp = root.resolve(&rel)?;
        if wp.abs().exists() && overwrite.get(&rel).copied() != Some(true) {
            skipped.push(rel);
            continue;
        }
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| StoreError::io(zip_path.to_path_buf(), e))?;
        total_read = total_read.saturating_add(buf.len() as u64);
        if total_read > MAX_ZIP_UNCOMPRESSED_BYTES {
            return Err(StoreError::InvalidArgument(
                "zip uncompressed bytes exceed 100 MiB limit".into(),
            ));
        }
        atomic_write(fs, wp.abs(), &buf)?;
        written.push(rel);
    }

    Ok(ZipImportSummary { written, skipped })
}

/// Commits an `ImportReport` (`.side` or Katalon) to disk, respecting per-file overwrite approval.
pub fn commit_import_report(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    report: &ImportReport,
    overwrite: &BTreeMap<String, bool>,
) -> Result<ImportCommitSummary, StoreError> {
    let mut written_tests = Vec::new();
    let mut written_elements = Vec::new();
    let mut skipped = Vec::new();

    for (rel, test) in &report.tests {
        let wp = root.resolve(rel)?;
        if wp.abs().exists() && overwrite.get(rel).copied() != Some(true) {
            skipped.push(rel.clone());
            continue;
        }
        let mut fresh = test.clone();
        fresh.id = new_test_id()?;
        let yaml = to_yaml(&fresh).map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
        atomic_write(fs, wp.abs(), yaml.as_bytes())?;
        written_tests.push(rel.clone());
    }

    for (key, entry) in &report.elements {
        save_element(fs, root, key, entry.clone())?;
        written_elements.push(key.clone());
    }

    Ok(ImportCommitSummary {
        written_tests,
        written_elements,
        skipped,
    })
}
