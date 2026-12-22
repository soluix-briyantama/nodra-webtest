//! An open workspace: manifest, change-detection registry, history store and watcher.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use noj_core::{
    callee_paths, compute_element_usage, find_cycle, has_errors, resolve_locator_order,
    validate_profile, validate_profile_name, validate_secret_name, Applied, Clock, DataRow,
    EditCommand, ElementEntry, ElementUsage, EnvironmentFile, ErrorCode, FileSystem, IssueSeverity,
    LocatorKind, LoginRateLimit, Profile, ProfileIssue, ProfileIssueCode, Test, ValidationContext,
    ValidationIssue, Workspace, WorkspaceId, TEST_SCHEMA_VERSION, WORKSPACE_SCHEMA_VERSION,
};

use crate::atomic::{atomic_write, clean_stale_temps};
use crate::baselines;
use crate::data;
use crate::elements::{self, FsElementSource, StoredElement};
use crate::environments;
use crate::error::StoreError;
use crate::history::SqliteHistoryStore;
use crate::manifest::{create_layout, manifest_path, read_manifest, ManifestLoad, MANIFEST_FILE};
use crate::path::WorkspaceRoot;
use crate::registry::{hash_bytes, FileRegistry};
use crate::state_dir::ensure_state_dir;
use crate::suites;
use crate::test_files::{self, test_rel, FsTestSource, TestLoad, TestSummary};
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

/// Editor view of an open test; `dirty` mirrors the registry flag.
#[derive(Debug, Clone)]
pub struct TestView {
    pub path: String,
    /// `None` when the file was saved by a newer schema.
    pub test: Option<Test>,
    pub read_only: Option<ReadOnly>,
    /// Raw file text, only for a newer-schema test.
    pub raw: Option<String>,
    pub dirty: bool,
}

/// Everything the engine needs to run an open test.
pub struct RunSnapshot {
    /// In-memory copy, including unsaved edits.
    pub test: Test,
    pub workspace_id: Option<WorkspaceId>,
    pub variables: BTreeMap<String, String>,
    pub secret_names: BTreeSet<String>,
    pub environment: Option<String>,
    pub env_vars: BTreeMap<String, String>,
    pub env_secret_names: BTreeSet<String>,
    pub login_rate_limit: Option<LoginRateLimit>,
    pub default_timeout_ms: u32,
    pub test_id_attribute: String,
    pub locator_order: Vec<LocatorKind>,
    pub test_source: FsTestSource,
    pub element_source: FsElementSource,
    pub workspace_root: PathBuf,
    /// Profile named by `settings.defaultProfile`; `Profile::default()` when none.
    pub profile: Profile,
    pub profile_name: Option<String>,
}

/// Resolves `dir` (or its deepest existing ancestor) through symlinks before containment check.
fn resolve_for_containment(fs: &dyn FileSystem, path: &Path) -> PathBuf {
    if let Ok(c) = fs.canonicalize(path) {
        return c;
    }
    let mut tail = Vec::new();
    let mut cur = path;
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        }
        if let Ok(mut c) = fs.canonicalize(parent) {
            for part in tail.into_iter().rev() {
                c.push(part);
            }
            return c;
        }
        cur = parent;
    }
    path.to_path_buf()
}

/// Containment test with symlink resolution, verbatim-prefix stripping, and Windows case folding.
fn is_inside(fs: &dyn FileSystem, dir: &str, root: &str) -> bool {
    let norm = |s: &str| {
        let s = s
            .strip_prefix(r"\\?\")
            .or_else(|| s.strip_prefix("//?/"))
            .unwrap_or(s);
        let s = s.replace('\\', "/");
        let s = s.trim_end_matches('/').to_owned();
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s
        }
    };
    let resolved = resolve_for_containment(fs, Path::new(dir));
    let (d, r) = (norm(&resolved.to_string_lossy()), norm(root));
    d == r || d.strip_prefix(&r).is_some_and(|rest| rest.starts_with('/'))
}

/// Outcome of `save_profile`: `saved == false` means error issues blocked the write.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileSave {
    pub saved: bool,
    pub issues: Vec<ProfileIssue>,
}

struct OpenTest {
    test: Option<Test>,
    read_only: Option<ReadOnly>,
    raw: Option<String>,
}

pub struct OpenWorkspace {
    deps: Deps,
    root: WorkspaceRoot,
    registry: Arc<Mutex<FileRegistry>>,
    open_tests: BTreeMap<String, OpenTest>,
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

/// Writes happen here (temp cleanup, `.noj-test/`, db); never call for a read-only workspace.
/// Infallible by design: any failure degrades to `HistoryStatus::Unavailable`.
fn bootstrap_history(
    deps: &Deps,
    root: &WorkspaceRoot,
) -> (Option<SqliteHistoryStore>, HistoryStatus) {
    let opened = clean_stale_temps(&*deps.fs, root.canonical())
        .and_then(|_| ensure_state_dir(&*deps.fs, root))
        .and_then(|dir| SqliteHistoryStore::open(&dir.join("noj-test.db"), deps.clock.clone()));
    match opened {
        Ok(h) => (Some(h), HistoryStatus::Ready),
        Err(e) => (
            None,
            HistoryStatus::Unavailable {
                code: e.code(),
                message: e.to_string(),
            },
        ),
    }
}

fn check_rel(root: &WorkspaceRoot, rel: &str) -> Result<(), StoreError> {
    let wp = root.resolve(rel)?;
    if wp.rel() == MANIFEST_FILE {
        Ok(())
    } else {
        // ponytail: file_reload and file_keep_edits stay manifest-only; tests use reload_test and keep_test_edits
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
            open_tests: BTreeMap::new(),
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
                let keep = ws
                    .settings
                    .as_ref()
                    .and_then(|s| s.retention.as_ref())
                    .and_then(|r| r.keep_runs)
                    .unwrap_or(crate::history::DEFAULT_KEEP_RUNS);
                self.info.read_only = None;
                self.info.name = ws.name.clone();
                self.info.id = Some(ws.id.clone());
                self.ws = Some(*ws);
                if self.history.is_some() {
                    let _ = self.prune_runs(keep);
                }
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

    /// The history store, or `HistoryUnavailable` when the workspace has none.
    pub(crate) fn history_store(&self) -> Result<&SqliteHistoryStore, StoreError> {
        self.history
            .as_ref()
            .ok_or_else(|| StoreError::HistoryUnavailable {
                reason: "history is not available for this workspace".into(),
            })
    }

    /// Canonical root; compare with `RunSnapshot::workspace_root` to detect a replaced workspace.
    pub fn canonical_root(&self) -> &std::path::Path {
        self.root.canonical()
    }

    pub fn deps(&self) -> &Deps {
        &self.deps
    }

    pub fn workspace_root(&self) -> &WorkspaceRoot {
        &self.root
    }

    pub fn manifest(&self) -> Option<&Workspace> {
        self.ws.as_ref()
    }

    fn manifest_loaded(&self) -> Result<&Workspace, StoreError> {
        self.ws.as_ref().ok_or_else(|| match &self.info.read_only {
            Some(ro) => StoreError::UnsupportedSchemaVersion {
                path: MANIFEST_FILE.into(),
                found: ro.found_version,
                supported: ro.supported_version,
            },
            None => StoreError::InvalidArgument("workspace manifest not loaded".into()),
        })
    }

    /// Profiles in name order plus the default name; empty when the manifest is not loaded.
    pub fn list_profiles(&self) -> (Vec<(String, Profile)>, Option<String>) {
        let Some(ws) = &self.ws else {
            return (Vec::new(), None);
        };
        let list = ws
            .profiles
            .iter()
            .map(|(n, p)| (n.clone(), p.clone()))
            .collect();
        let default = ws.settings.as_ref().and_then(|s| s.default_profile.clone());
        (list, default)
    }

    pub fn save_profile(
        &mut self,
        name: &str,
        mut profile: Profile,
        make_default: bool,
    ) -> Result<ProfileSave, StoreError> {
        let current = self.manifest_loaded()?;
        let mut issues: Vec<ProfileIssue> = validate_profile_name(name).into_iter().collect();
        issues.extend(validate_profile(&profile));
        if let Some(dir) = &profile.user_data_dir {
            if is_inside(
                self.deps.fs.as_ref(),
                dir,
                &self.root.canonical().to_string_lossy(),
            ) {
                issues.push(ProfileIssue {
                    field: "userDataDir".into(),
                    code: ProfileIssueCode::ProfileDirInWorkspace,
                    severity: IssueSeverity::Warning,
                    message: "The profile directory is inside the workspace folder. Git would pick up its cookies and history".into(),
                });
            }
        }
        if has_errors(&issues) {
            return Ok(ProfileSave {
                saved: false,
                issues,
            });
        }
        let mut ws = current.clone();
        if let Some(old) = ws.profiles.get(name) {
            profile.extra = old.extra.clone();
        }
        ws.profiles.insert(name.to_owned(), profile);
        if make_default {
            ws.settings.get_or_insert_default().default_profile = Some(name.to_owned());
        }
        self.save_workspace(&ws)?;
        Ok(ProfileSave {
            saved: true,
            issues,
        })
    }

    /// Declared secret names (sorted; values live in OS credential store, never in YAML).
    pub fn secret_names(&self) -> Vec<String> {
        self.ws
            .as_ref()
            .map(|w| w.secrets.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Declares a secret name in `noj-test.workspace.yml`. Idempotent if already present.
    pub fn bind_secret(&mut self, name: &str) -> Result<(), StoreError> {
        validate_secret_name(name)?;
        let current = self.manifest_loaded()?.clone();
        if current.secrets.contains(name) {
            return Ok(());
        }
        let mut ws = current;
        ws.secrets.insert(name.to_owned());
        self.save_workspace(&ws)
    }

    /// Removes a secret name from `noj-test.workspace.yml`. Idempotent if absent.
    pub fn unbind_secret(&mut self, name: &str) -> Result<(), StoreError> {
        let current = self.manifest_loaded()?.clone();
        if !current.secrets.contains(name) {
            return Ok(());
        }
        let mut ws = current;
        ws.secrets.remove(name);
        self.save_workspace(&ws)
    }

    pub fn list_elements(&self) -> Result<Vec<StoredElement>, StoreError> {
        elements::list_elements(&*self.deps.fs, &self.root)
    }

    pub fn save_element(
        &mut self,
        key: &str,
        entry: ElementEntry,
    ) -> Result<StoredElement, StoreError> {
        self.manifest_loaded()?;
        elements::save_element(&*self.deps.fs, &self.root, key, entry)
    }

    pub fn delete_element(&mut self, key: &str) -> Result<(), StoreError> {
        self.manifest_loaded()?;
        elements::delete_element(&*self.deps.fs, &self.root, key)
    }

    pub fn save_draft(&self, draft: crate::drafts::RecorderDraft) -> Result<(), StoreError> {
        let h = self
            .history
            .as_ref()
            .ok_or_else(|| StoreError::HistoryUnavailable {
                reason: "history database unavailable".into(),
            })?;
        h.save_draft(draft)
    }

    pub fn list_drafts(&self) -> Result<Vec<crate::drafts::RecorderDraft>, StoreError> {
        let Some(h) = self.history.as_ref() else {
            return Ok(Vec::new());
        };
        h.list_drafts()
    }

    pub fn delete_draft(&self, id: &str) -> Result<(), StoreError> {
        let h = self
            .history
            .as_ref()
            .ok_or_else(|| StoreError::HistoryUnavailable {
                reason: "history database unavailable".into(),
            })?;
        h.delete_draft(id.to_owned())
    }

    /// Commits a recorder draft to `tests/<path>.yml` and deletes the draft from SQLite (E05-S06).
    pub fn commit_draft(
        &mut self,
        draft_id: &str,
        test_name: &str,
    ) -> Result<TestView, StoreError> {
        let h = self
            .history
            .as_ref()
            .ok_or_else(|| StoreError::HistoryUnavailable {
                reason: "history database unavailable".into(),
            })?;
        let draft = h
            .get_draft(draft_id)?
            .ok_or_else(|| StoreError::InvalidArgument(format!("draft not found: {draft_id}")))?;
        let view = self.create_test(test_name)?;
        let path = view.path.clone();
        if let Some(open) = self.open_tests.get_mut(&path) {
            if let Some(t) = open.test.as_mut() {
                t.steps = draft.steps;
            }
        }
        let saved = self.save_test(&path)?;
        let _ = self.delete_draft(draft_id);
        Ok(saved)
    }

    pub fn element_usage(&self, key: &str) -> Result<Vec<ElementUsage>, StoreError> {
        let summaries = self.list_tests()?;
        let mut loaded: Vec<(String, Test)> = Vec::new();
        for s in summaries {
            if let Some(open) = self.open_tests.get(&s.path).and_then(|o| o.test.as_ref()) {
                loaded.push((s.path, open.clone()));
            } else if let Ok((TestLoad::Current(t), _, _)) =
                test_files::read_test(&*self.deps.fs, &self.root, &s.path)
            {
                loaded.push((s.path, *t));
            }
        }
        let refs: Vec<(String, &Test)> = loaded.iter().map(|(p, t)| (p.clone(), t)).collect();
        let mut map = compute_element_usage(&refs);
        Ok(map.remove(key).unwrap_or_default())
    }

    pub fn save_workspace(&mut self, ws: &Workspace) -> Result<(), StoreError> {
        self.manifest_loaded()?;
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

    /// `test_rel` + `resolve` for every test path argument; returns the registry key.
    fn test_key(&self, path: &str) -> Result<String, StoreError> {
        let rel = test_rel(path)?;
        self.root.resolve(&rel)?;
        Ok(rel)
    }

    fn open_state(&self, path: &str) -> Result<&OpenTest, StoreError> {
        self.open_tests
            .get(path)
            .ok_or_else(|| StoreError::InvalidArgument(format!("test is not open: {path}")))
    }

    fn view(&self, path: &str, rel: &str) -> Result<TestView, StoreError> {
        let o = self.open_state(path)?;
        let dirty = self.reg()?.is_dirty(rel);
        Ok(TestView {
            path: path.to_owned(),
            test: o.test.clone(),
            read_only: o.read_only.clone(),
            raw: o.raw.clone(),
            dirty,
        })
    }

    fn newer_err(rel: &str, ro: &ReadOnly) -> StoreError {
        StoreError::UnsupportedSchemaVersion {
            path: rel.to_owned(),
            found: ro.found_version,
            supported: ro.supported_version,
        }
    }

    fn to_open(load: TestLoad, text: String) -> OpenTest {
        match load {
            TestLoad::Current(t) => OpenTest {
                test: Some(*t),
                read_only: None,
                raw: None,
            },
            TestLoad::Newer { found, .. } => OpenTest {
                test: None,
                read_only: Some(ReadOnly {
                    found_version: found,
                    supported_version: TEST_SCHEMA_VERSION,
                }),
                raw: Some(text),
            },
        }
    }

    pub fn list_tests(&self) -> Result<Vec<TestSummary>, StoreError> {
        test_files::list_tests(&*self.deps.fs, &self.root)
    }

    pub fn create_test(&mut self, name: &str) -> Result<TestView, StoreError> {
        let id = crate::ids::new_test_id()?;
        let (path, test, hash) =
            test_files::create_test_file(&*self.deps.fs, &self.root, name, id, &|p| {
                self.open_tests.keys().any(|k| k.eq_ignore_ascii_case(p))
            })?;
        let rel = self.test_key(&path)?;
        {
            let mut reg = self.reg()?;
            reg.set_baseline(&rel, hash);
            reg.set_dirty(&rel, false);
        }
        self.open_tests.insert(
            path.clone(),
            OpenTest {
                test: Some(test),
                read_only: None,
                raw: None,
            },
        );
        self.view(&path, &rel)
    }

    /// Opens `path`, or re-reads it when the cached copy has no unsaved edits and the file
    /// changed on disk. A cached test whose file was deleted stays cached.
    pub fn read_test(&mut self, path: &str) -> Result<TestView, StoreError> {
        let rel = self.test_key(path)?;
        let cached = self.open_tests.contains_key(path);
        if !cached || (!self.reg()?.is_dirty(&rel) && self.changed_on_disk(&rel)?) {
            let (load, hash, text) = test_files::read_test(&*self.deps.fs, &self.root, path)?;
            self.reg()?.set_baseline(&rel, hash);
            self.open_tests
                .insert(path.to_owned(), Self::to_open(load, text));
        }
        self.view(path, &rel)
    }

    /// True when the file exists and its hash differs from the registry baseline.
    fn changed_on_disk(&self, rel: &str) -> Result<bool, StoreError> {
        let abs = self.root.resolve(rel)?.abs().to_path_buf();
        match self.deps.fs.read(&abs) {
            Ok(b) => Ok(self.reg()?.baseline(rel) != Some(hash_bytes(&b))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(StoreError::io(&abs, e)),
        }
    }

    /// Every version of `path` a run could execute, for the script trust scan: the open copy
    /// (a run's main test) and, if it has unsaved edits, also the disk content (what
    /// `runTest` callers load).
    pub(crate) fn test_versions(&mut self, path: &str) -> Vec<Test> {
        // An unreadable file keeps the cached copy runnable, so it must still be scanned.
        let (open, dirty) = match self.read_test(path) {
            Ok(view) => (view.test, view.dirty),
            Err(_) => (
                self.open_tests.get(path).and_then(|o| o.test.clone()),
                false,
            ),
        };
        let mut versions: Vec<Test> = open.into_iter().collect();
        if dirty {
            if let Ok((TestLoad::Current(t), _, _)) =
                test_files::read_test(&*self.deps.fs, &self.root, path)
            {
                versions.push(*t);
            }
        }
        versions
    }

    pub fn apply_edit(
        &mut self,
        path: &str,
        cmd: EditCommand,
    ) -> Result<(TestView, Applied), StoreError> {
        let rel = self.test_key(path)?;
        let open = self.open_state(path)?;
        if let Some(ro) = &open.read_only {
            return Err(Self::newer_err(&rel, ro));
        }
        // `test` is Some whenever `read_only` is None.
        let mut test = open
            .test
            .clone()
            .ok_or_else(|| StoreError::InvalidArgument(format!("test is not loaded: {path}")))?;
        let applied = noj_core::apply(&mut test, &cmd)
            .map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
        self.reg()?.set_dirty(&rel, true);
        if let Some(o) = self.open_tests.get_mut(path) {
            o.test = Some(test);
        }
        Ok((self.view(path, &rel)?, applied))
    }

    pub fn save_test(&mut self, path: &str) -> Result<TestView, StoreError> {
        let rel = self.test_key(path)?;
        let open = self.open_state(path)?;
        if let Some(ro) = &open.read_only {
            return Err(Self::newer_err(&rel, ro));
        }
        let test = open
            .test
            .clone()
            .ok_or_else(|| StoreError::InvalidArgument(format!("test is not loaded: {path}")))?;
        // Cycle check before any disk write of this test.
        let graph = test_files::call_graph(&*self.deps.fs, &self.root, (path, &test));
        if let Some(cycle) = find_cycle(&graph, path) {
            return Err(StoreError::CircularCall {
                path: path.to_owned(),
                cycle,
            });
        }
        let abs = self.root.resolve(&rel)?.abs().to_path_buf();
        let old = self.reg()?.baseline(&rel);
        let on_disk = match self.deps.fs.read(&abs) {
            Ok(b) => Some(hash_bytes(&b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(StoreError::io(&abs, e)),
        };
        // A missing file with a cleared baseline may be re-created.
        if on_disk != old {
            return Err(StoreError::FileChangedOnDisk { path: rel });
        }
        let bytes = to_yaml(&test)?.into_bytes();
        // New baseline first: the watcher event of our own write must hash-match and be ignored.
        self.reg()?.set_baseline(&rel, hash_bytes(&bytes));
        if let Err(e) = test_files::write_test(&*self.deps.fs, &self.root, path, &test) {
            // Best effort: the write error is the one to report.
            if let Ok(mut reg) = self.reg() {
                match old {
                    Some(h) => reg.set_baseline(&rel, h),
                    None => reg.clear_baseline(&rel),
                }
            }
            return Err(e);
        }
        if let Ok(mut reg) = self.reg() {
            reg.set_dirty(&rel, false);
        }
        self.view(path, &rel)
    }

    pub fn validate_test(&self, path: &str) -> Result<Vec<ValidationIssue>, StoreError> {
        self.test_key(path)?;
        let open = self.open_state(path)?;
        let Some(test) = &open.test else {
            return Ok(Vec::new());
        };
        let callees = callee_paths(test)
            .into_iter()
            .map(|c| {
                let info = test_files::callee_info(&*self.deps.fs, &self.root, &c);
                (c, info)
            })
            .collect();
        let known_elements = elements::element_keys(&*self.deps.fs, &self.root).ok();
        let default_env_name = self
            .ws
            .as_ref()
            .and_then(|w| w.settings.as_ref())
            .and_then(|s| s.default_environment.as_deref());
        let default_env = default_env_name
            .and_then(|name| environments::read_environment(&self.root, &*self.deps.fs, name).ok());
        let ctx = ValidationContext {
            variables: self.ws.as_ref().map(|w| {
                let mut vars: BTreeSet<String> = w
                    .variables
                    .keys()
                    .chain(w.secrets.iter())
                    .cloned()
                    .collect();
                if let Some(env) = &default_env {
                    vars.extend(env.variables.keys().cloned());
                    vars.extend(env.secrets.iter().cloned());
                    if env.base_url.is_some() {
                        vars.insert("base_url".to_owned());
                    }
                }
                vars
            }),
            elements: known_elements,
            callees,
        };
        Ok(noj_core::validate_test(test, &ctx))
    }

    pub fn list_environments(&self) -> Result<Vec<EnvironmentFile>, StoreError> {
        environments::list_environments(&self.root, &*self.deps.fs)
    }

    pub fn read_environment(&self, name: &str) -> Result<EnvironmentFile, StoreError> {
        environments::read_environment(&self.root, &*self.deps.fs, name)
    }

    pub fn save_environment(&self, env: &EnvironmentFile) -> Result<(), StoreError> {
        if let Some(ro) = &self.info.read_only {
            return Err(Self::newer_err(MANIFEST_FILE, ro));
        }
        environments::save_environment(&self.root, &*self.deps.fs, env)
    }

    pub fn delete_environment(&self, name: &str) -> Result<(), StoreError> {
        if let Some(ro) = &self.info.read_only {
            return Err(Self::newer_err(MANIFEST_FILE, ro));
        }
        environments::delete_environment(&self.root, &*self.deps.fs, name)
    }

    pub fn list_suites(&self) -> Result<Vec<noj_core::SuiteFile>, StoreError> {
        suites::list_suites(&self.root, &*self.deps.fs)
    }

    pub fn read_suite(&self, name: &str) -> Result<noj_core::SuiteFile, StoreError> {
        suites::read_suite(&self.root, &*self.deps.fs, name)
    }

    pub fn save_suite(&self, suite: &noj_core::SuiteFile) -> Result<(), StoreError> {
        if let Some(ro) = &self.info.read_only {
            return Err(Self::newer_err(MANIFEST_FILE, ro));
        }
        suites::save_suite(&self.root, &*self.deps.fs, suite)
    }

    pub fn delete_suite(&self, name: &str) -> Result<(), StoreError> {
        if let Some(ro) = &self.info.read_only {
            return Err(Self::newer_err(MANIFEST_FILE, ro));
        }
        suites::delete_suite(&self.root, &*self.deps.fs, name)
    }

    pub fn resolve_suite_tests(
        &self,
        suite: &noj_core::SuiteFile,
    ) -> Result<Vec<String>, StoreError> {
        suites::resolve_suite_tests(&self.root, &*self.deps.fs, suite)
    }

    pub fn load_data_file(&self, rel_path: &str) -> Result<Vec<DataRow>, StoreError> {
        data::load_data_file(&self.root, &*self.deps.fs, rel_path)
    }

    pub fn keep_runs_limit(&self) -> u32 {
        self.ws
            .as_ref()
            .and_then(|w| w.settings.as_ref())
            .and_then(|s| s.retention.as_ref())
            .and_then(|r| r.keep_runs)
            .unwrap_or(crate::history::DEFAULT_KEEP_RUNS)
    }

    pub fn prune_configured_runs(&self) -> Result<crate::history::PruneReport, StoreError> {
        self.prune_runs(self.keep_runs_limit())
    }

    pub fn run_snapshot(&self, path: &str) -> Result<RunSnapshot, StoreError> {
        self.run_snapshot_with_env(path, None)
    }

    pub fn run_snapshot_with_env(
        &self,
        path: &str,
        env_name: Option<&str>,
    ) -> Result<RunSnapshot, StoreError> {
        let rel = self.test_key(path)?;
        let open = self.open_state(path)?;
        if let Some(ro) = &open.read_only {
            return Err(Self::newer_err(&rel, ro));
        }
        let test = open
            .test
            .clone()
            .ok_or_else(|| StoreError::InvalidArgument(format!("test is not open: {path}")))?;
        // Manifest newer than supported => `ws` is None => empty variables and defaults.
        let ws = self.ws.as_ref();
        let settings = ws.and_then(|w| w.settings.as_ref());
        let profile_name = settings.and_then(|s| s.default_profile.clone());
        let profile = match (&profile_name, ws) {
            (Some(n), Some(w)) => w.profiles.get(n).cloned().ok_or_else(|| {
                StoreError::InvalidArgument(format!("profile {n} is not defined in the workspace"))
            })?,
            _ => Profile::default(),
        };
        let active_env_name = env_name
            .map(str::to_owned)
            .or_else(|| settings.and_then(|s| s.default_environment.clone()));
        let (env_vars, env_secret_names, login_rate_limit) = if let Some(name) = &active_env_name {
            let env = environments::read_environment(&self.root, &*self.deps.fs, name)?;
            let mut vars = env.variables;
            if let Some(base_url) = env.base_url {
                vars.entry("base_url".to_owned()).or_insert(base_url);
            }
            (vars, env.secrets, env.login_rate_limit)
        } else {
            (BTreeMap::new(), BTreeSet::new(), None)
        };
        Ok(RunSnapshot {
            profile,
            profile_name,
            test,
            workspace_id: ws.map(|w| w.id.clone()),
            variables: ws.map(|w| w.variables.clone()).unwrap_or_default(),
            secret_names: ws.map(|w| w.secrets.clone()).unwrap_or_default(),
            environment: active_env_name,
            env_vars,
            env_secret_names,
            login_rate_limit,
            default_timeout_ms: settings.and_then(|s| s.timeout_ms).unwrap_or(10_000),
            test_id_attribute: settings
                .and_then(|s| s.test_id_attribute.clone())
                .unwrap_or_else(|| "data-testid".to_owned()),
            locator_order: resolve_locator_order(settings.and_then(|s| s.locator_order.as_deref())),
            test_source: FsTestSource {
                fs: Arc::clone(&self.deps.fs),
                root: self.root.clone(),
            },
            element_source: FsElementSource::load(&*self.deps.fs, &self.root)?,
            workspace_root: self.root.canonical().to_path_buf(),
        })
    }

    pub fn reload_test(&mut self, path: &str, discard_edits: bool) -> Result<TestView, StoreError> {
        let rel = self.test_key(path)?;
        if !discard_edits && self.reg()?.is_dirty(&rel) {
            return Err(StoreError::UnsavedEdits { path: rel });
        }
        let (load, hash, text) = test_files::read_test(&*self.deps.fs, &self.root, path)?;
        {
            let mut reg = self.reg()?;
            reg.set_baseline(&rel, hash);
            reg.set_dirty(&rel, false);
        }
        self.open_tests
            .insert(path.to_owned(), Self::to_open(load, text));
        self.view(path, &rel)
    }

    pub fn keep_test_edits(&mut self, path: &str) -> Result<(), StoreError> {
        let rel = self.test_key(path)?;
        self.open_state(path)?;
        let abs = self.root.resolve(&rel)?.abs().to_path_buf();
        match self.deps.fs.read(&abs) {
            Ok(b) => self.reg()?.set_baseline(&rel, hash_bytes(&b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.reg()?.clear_baseline(&rel),
            Err(e) => return Err(StoreError::io(abs, e)),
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

    pub fn accept_baseline(&self, name: &str, png_base64: &str) -> Result<String, StoreError> {
        baselines::save_baseline(&*self.deps.fs, &self.root, name, png_base64)
    }

    /// Promotes `promoted` to the front of `element_key`'s locator list (deduplicating exact matches).
    pub fn apply_heal_promotion(
        &self,
        element_key: &str,
        promoted: noj_core::Locator,
    ) -> Result<StoredElement, StoreError> {
        let all = elements::list_elements(&*self.deps.fs, &self.root)?;
        let existing = all
            .into_iter()
            .find(|e| e.key == element_key)
            .ok_or_else(|| {
                StoreError::InvalidArgument(format!("element '{element_key}' not found"))
            })?;
        let mut entry = existing.entry;
        let mut next = Vec::with_capacity(entry.locators.len() + 1);
        next.push(promoted.clone());
        for loc in entry.locators {
            if loc != promoted {
                next.push(loc);
            }
        }
        entry.locators = next;
        elements::save_element(&*self.deps.fs, &self.root, element_key, entry)
    }
}
