//! An open workspace: manifest, change-detection registry, history store and watcher.
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use tl_core::{Clock, ErrorCode, FileSystem, Workspace, WorkspaceId, WORKSPACE_SCHEMA_VERSION};

use crate::atomic::{atomic_write, clean_stale_temps};
use crate::error::StoreError;
use crate::history::SqliteHistoryStore;
use crate::manifest::{create_layout, manifest_path, read_manifest, ManifestLoad, MANIFEST_FILE};
use crate::path::WorkspaceRoot;
use crate::registry::{hash_bytes, FileRegistry};
use crate::state_dir::ensure_state_dir;
use crate::watch::{ChangeSink, WorkspaceWatcher};
use crate::yaml::to_yaml;

#[derive(Clone)]
pub struct Deps {
    pub fs: Arc<dyn FileSystem>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOnly {
    pub found_version: u32,
    pub supported_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryStatus {
    Ready,
    Unavailable { code: ErrorCode, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub root: String,
    pub name: String,
    pub id: Option<WorkspaceId>,
    pub read_only: Option<ReadOnly>,
    pub history: HistoryStatus,
}

pub struct OpenWorkspace {
    deps: Deps,
    root: WorkspaceRoot,
    registry: Arc<Mutex<FileRegistry>>,
    info: WorkspaceInfo,
    ws: Option<Workspace>,
    history: Option<SqliteHistoryStore>,
    watcher: Option<WorkspaceWatcher>,
}

fn newer_status(found: u32) -> (ReadOnly, HistoryStatus) {
    (
        ReadOnly {
            found_version: found,
            supported_version: WORKSPACE_SCHEMA_VERSION,
        },
        HistoryStatus::Unavailable {
            code: ErrorCode::UnsupportedSchemaVersion,
            message: "workspace is read-only".into(),
        },
    )
}

/// Writes happen here (temp cleanup, `.testlite/`, db); never call for a read-only workspace.
/// Infallible by design: any failure degrades to `HistoryStatus::Unavailable`.
fn bootstrap_history(
    deps: &Deps,
    root: &WorkspaceRoot,
) -> Result<(Option<SqliteHistoryStore>, HistoryStatus), StoreError> {
    clean_stale_temps(&*deps.fs, root.canonical())?;
    let dir = ensure_state_dir(&*deps.fs, root)?;
    Ok(
        match SqliteHistoryStore::open(&dir.join("testlite.db"), deps.clock.clone()) {
            Ok(h) => (Some(h), HistoryStatus::Ready),
            Err(e) => (
                None,
                HistoryStatus::Unavailable {
                    code: e.code(),
                    message: e.to_string(),
                },
            ),
        },
    )
}

fn check_rel(root: &WorkspaceRoot, rel: &str) -> Result<(), StoreError> {
    let wp = root.resolve(rel)?;
    if wp.rel() == MANIFEST_FILE {
        Ok(())
    } else {
        // ponytail: only the manifest is a tracked file in E01, E02 generalizes
        Err(StoreError::InvalidArgument("unsupported file".into()))
    }
}

impl OpenWorkspace {
    pub fn create(dir: &Path, name: &str, id: WorkspaceId, deps: Deps) -> Result<Self, StoreError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 200 {
            return Err(StoreError::InvalidArgument(
                "workspace name must be 1-200 characters".into(),
            ));
        }
        deps.fs
            .create_dir_all(dir)
            .map_err(|e| StoreError::io(dir, e))?;
        let root = WorkspaceRoot::open(dir)?;
        create_layout(&*deps.fs, &root, &Workspace::new(id, name.to_owned()))?;
        Self::open_root(root, deps)
    }

    pub fn open(dir: &Path, deps: Deps) -> Result<Self, StoreError> {
        Self::open_root(WorkspaceRoot::open(dir)?, deps)
    }

    fn open_root(root: WorkspaceRoot, deps: Deps) -> Result<Self, StoreError> {
        let (load, hash) = read_manifest(&*deps.fs, &root)?;
        let mut registry = FileRegistry::default();
        registry.set_baseline(MANIFEST_FILE, hash);
        let mut me = Self {
            info: WorkspaceInfo {
                root: root.display_string(),
                name: String::new(),
                id: None,
                read_only: None,
                history: HistoryStatus::Ready,
            },
            deps,
            root,
            registry: Arc::new(Mutex::new(registry)),
            ws: None,
            history: None,
            watcher: None,
        };
        me.apply_load(load);
        Ok(me)
    }

    /// Sets in-memory state from a manifest load; bootstraps history when the workspace is writable.
    /// New state is computed first and assigned together so `ws`, `read_only` and `history` stay consistent.
    fn apply_load(&mut self, load: ManifestLoad) {
        match load {
            ManifestLoad::Newer { found, header } => {
                let (ro, hist) = newer_status(found);
                self.info.name = header
                    .name
                    .as_ref()
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| self.folder_name());
                self.info.id = header
                    .id
                    .as_ref()
                    .and_then(|v| v.as_str())
                    .and_then(|s| WorkspaceId::parse(s).ok());
                self.info.read_only = Some(ro);
                self.info.history = hist;
                self.ws = None;
                self.history = None; // drops the writer thread
            }
            ManifestLoad::Current(ws) => {
                if self.history.is_none() || self.info.read_only.is_some() {
                    self.history = None; // release the db before reopening
                    let (h, status) = bootstrap_history(&self.deps, &self.root);
                    self.history = h;
                    self.info.history = status;
                }
                self.info.read_only = None;
                self.info.name = ws.name.clone();
                self.info.id = Some(ws.id.clone());
                self.ws = Some(*ws);
            }
        }
    }

    fn folder_name(&self) -> String {
        self.root
            .canonical()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// A poisoned lock means another thread panicked mid-update: reported as `Corrupt`
    /// (no dedicated variant, none added).
    fn reg(&self) -> Result<MutexGuard<'_, FileRegistry>, StoreError> {
        self.registry.lock().map_err(|_| StoreError::Corrupt {
            path: self.root.canonical().to_path_buf(),
            message: "file registry lock poisoned".into(),
        })
    }

    pub fn info(&self) -> WorkspaceInfo {
        self.info.clone()
    }

    pub fn workspace(&self) -> Option<&Workspace> {
        self.ws.as_ref()
    }

    pub fn history(&self) -> Option<&SqliteHistoryStore> {
        self.history.as_ref()
    }

    pub fn save_workspace(&mut self, ws: &Workspace) -> Result<(), StoreError> {
        if self.ws.is_none() {
            return Err(match &self.info.read_only {
                Some(ro) => StoreError::UnsupportedSchemaVersion {
                    path: MANIFEST_FILE.into(),
                    found: ro.found_version,
                    supported: ro.supported_version,
                },
                None => StoreError::InvalidArgument("workspace manifest not loaded".into()),
            });
        }
        let path = manifest_path(&self.root)?;
        let current = self
            .deps
            .fs
            .read(&path)
            .map_err(|e| StoreError::io(&path, e))?;
        let old = self.reg()?.baseline(MANIFEST_FILE);
        if old != Some(hash_bytes(&current)) {
            return Err(StoreError::FileChangedOnDisk {
                path: MANIFEST_FILE.into(),
            });
        }
        let bytes = to_yaml(ws)?.into_bytes();
        // New baseline first: the watcher event of our own write must hash-match and be ignored.
        self.reg()?.set_baseline(MANIFEST_FILE, hash_bytes(&bytes));
        if let Err(e) = atomic_write(&*self.deps.fs, &path, &bytes) {
            // Best effort: the write error is the one to report.
            if let Ok(mut reg) = self.reg() {
                match old {
                    Some(h) => reg.set_baseline(MANIFEST_FILE, h),
                    None => reg.clear_baseline(MANIFEST_FILE),
                }
            }
            return Err(e);
        }
        // The file is written: commit memory first, registry bookkeeping is best effort
        // (a poisoned lock must not turn a durable save into an error).
        self.info.name = ws.name.clone();
        self.info.id = Some(ws.id.clone());
        self.ws = Some(ws.clone());
        if let Ok(mut reg) = self.reg() {
            reg.set_dirty(MANIFEST_FILE, false);
        }
        Ok(())
    }

    pub fn watch(&mut self, sink: ChangeSink) -> Result<(), StoreError> {
        self.watcher = None;
        self.watcher = Some(WorkspaceWatcher::start(
            &self.root,
            self.deps.fs.clone(),
            self.registry.clone(),
            sink,
        )?);
        Ok(())
    }

    pub fn reload_file(
        &mut self,
        rel: &str,
        discard_edits: bool,
    ) -> Result<WorkspaceInfo, StoreError> {
        check_rel(&self.root, rel)?;
        if !discard_edits && self.reg()?.is_dirty(MANIFEST_FILE) {
            return Err(StoreError::UnsavedEdits {
                path: MANIFEST_FILE.into(),
            });
        }
        let (load, hash) = read_manifest(&*self.deps.fs, &self.root)?;
        {
            let mut reg = self.reg()?;
            reg.set_baseline(MANIFEST_FILE, hash);
            reg.set_dirty(MANIFEST_FILE, false);
        }
        self.apply_load(load);
        Ok(self.info())
    }

    pub fn keep_edits(&mut self, rel: &str) -> Result<(), StoreError> {
        check_rel(&self.root, rel)?;
        let path = manifest_path(&self.root)?;
        match self.deps.fs.read(&path) {
            Ok(b) => self.reg()?.set_baseline(MANIFEST_FILE, hash_bytes(&b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.reg()?.clear_baseline(MANIFEST_FILE)
            }
            Err(e) => return Err(StoreError::io(path, e)),
        }
        Ok(())
    }

    /// `rel` must be a tracked file; unknown names are ignored (no-op) as this is infallible.
    pub fn set_dirty(&self, rel: &str, dirty: bool) {
        if let Ok(mut reg) = self.registry.lock() {
            reg.set_dirty(rel, dirty);
        }
    }
}
