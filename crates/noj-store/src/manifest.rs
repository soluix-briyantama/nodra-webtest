//! Workspace marker file: read with a schema gate, create the folder layout.
use std::path::PathBuf;

use noj_core::{
    classify_schema, FileSystem, SchemaStatus, Workspace, WorkspaceHeader, WORKSPACE_SCHEMA_VERSION,
};

use crate::error::StoreError;
use crate::path::WorkspaceRoot;
use crate::registry::hash_bytes;
use crate::state_dir::ensure_state_dir;
use crate::yaml::{from_yaml, to_yaml};

pub const MANIFEST_FILE: &str = "noj-test.workspace.yml";
pub const LAYOUT_DIRS: [&str; 5] = ["tests", "elements", "suites", "environments", "data"];

#[derive(Debug)]
pub enum ManifestLoad {
    Current(Box<Workspace>),
    /// Saved by a newer noj-test: only the header is read, the body is never typed-parsed.
    Newer {
        found: u32,
        header: WorkspaceHeader,
    },
}

pub(crate) fn manifest_path(root: &WorkspaceRoot) -> Result<PathBuf, StoreError> {
    Ok(root.resolve(MANIFEST_FILE)?.abs().to_path_buf())
}

/// Returns the load result and the hash of the raw file bytes.
pub fn read_manifest(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
) -> Result<(ManifestLoad, u64), StoreError> {
    let path = manifest_path(root)?;
    let bytes = match fs.read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(StoreError::NotAWorkspace {
                path: root.canonical().to_path_buf(),
            })
        }
        Err(e) => return Err(StoreError::io(path, e)),
    };
    let hash = hash_bytes(&bytes);
    let text = String::from_utf8(bytes).map_err(|e| StoreError::Parse {
        path: MANIFEST_FILE.to_owned(),
        line: None,
        column: None,
        message: format!("not valid UTF-8: {e}"),
    })?;
    let header: WorkspaceHeader = from_yaml(MANIFEST_FILE, &text)?;
    let status = classify_schema(header.schema_version, WORKSPACE_SCHEMA_VERSION).map_err(|e| {
        StoreError::Parse {
            path: MANIFEST_FILE.to_owned(),
            line: None,
            column: None,
            message: e.to_string(),
        }
    })?;
    match status {
        SchemaStatus::Supported => Ok((
            ManifestLoad::Current(Box::new(from_yaml(MANIFEST_FILE, &text)?)),
            hash,
        )),
        SchemaStatus::Newer { found } => Ok((ManifestLoad::Newer { found, header }, hash)),
    }
}

/// Creates the layout; the marker is written last so a crash leaves no half workspace.
pub fn create_layout(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    ws: &Workspace,
) -> Result<u64, StoreError> {
    let path = manifest_path(root)?;
    if fs.is_file(&path) {
        return Err(StoreError::WorkspaceExists {
            path: root.canonical().to_path_buf(),
        });
    }
    for d in LAYOUT_DIRS {
        let p = root.resolve(d)?.abs().to_path_buf();
        fs.create_dir_all(&p).map_err(|e| StoreError::io(p, e))?;
    }
    ensure_state_dir(fs, root)?;
    let bytes = to_yaml(ws)?.into_bytes();
    match fs.create_new_synced(&path, &bytes) {
        Ok(()) => Ok(hash_bytes(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(StoreError::WorkspaceExists {
                path: root.canonical().to_path_buf(),
            })
        }
        Err(e) => Err(StoreError::io(path, e)),
    }
}
