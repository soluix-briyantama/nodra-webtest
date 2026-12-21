//! Debounced external-change detection for a workspace folder (SEC-70).
use crate::registry::{hash_bytes, FileRegistry};
use crate::{StoreError, WorkspaceRoot, TEMP_SUFFIX};
use noj_core::FileSystem;
use notify_debouncer_full::notify::{EventKind, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{new_debouncer, DebounceEventResult, Debouncer, RecommendedCache};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Created,
    Modified,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceChange {
    /// Workspace-relative, `/`-separated.
    pub path: String,
    pub kind: ChangeKind,
    /// The file has unsaved edits in memory.
    pub conflict: bool,
}

pub type ChangeSink = Arc<dyn Fn(WorkspaceChange) + Send + Sync>;

/// Stops watching when dropped.
pub struct WorkspaceWatcher {
    _debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
}

impl WorkspaceWatcher {
    pub fn start(
        root: &WorkspaceRoot,
        fs: Arc<dyn FileSystem>,
        registry: Arc<Mutex<FileRegistry>>,
        sink: ChangeSink,
    ) -> Result<Self, StoreError> {
        let handler_root = root.clone();
        let handler = move |result: DebounceEventResult| {
            // ponytail: watcher errors (e.g. buffer overflow) are not surfaced, add an overflow signal to ChangeSink when the UI needs a full rescan
            let Ok(events) = result else { return };
            // Collapse duplicates per path; the last event wins.
            let mut batch: Vec<(String, bool, bool)> = Vec::new(); // (rel, removed, created)
            for ev in &events {
                let removed = matches!(ev.kind, EventKind::Remove(_));
                let created = matches!(ev.kind, EventKind::Create(_));
                if !(removed || created || matches!(ev.kind, EventKind::Modify(_))) {
                    continue;
                }
                for p in &ev.paths {
                    let Some(wp) = handler_root.relativize(p) else {
                        continue; // outside the root never reaches the sink
                    };
                    let rel = wp.rel().to_owned();
                    if ignored(&rel) {
                        continue;
                    }
                    batch.retain(|(r, _, _)| *r != rel);
                    batch.push((rel, removed, created));
                }
            }
            for (rel, removed, created) in batch {
                if let Some(change) =
                    classify(&handler_root, &*fs, &registry, rel, removed, created)
                {
                    sink(change);
                }
            }
        };
        let mut debouncer = new_debouncer(Duration::from_millis(300), None, handler)
            .map_err(|e| StoreError::io(root.canonical(), io::Error::other(e)))?;
        debouncer
            .watch(root.canonical(), RecursiveMode::Recursive)
            .map_err(|e| StoreError::io(root.canonical(), io::Error::other(e)))?;
        Ok(Self {
            _debouncer: debouncer,
        })
    }
}

fn ignored(rel: &str) -> bool {
    let first = rel.split('/').next().unwrap_or("");
    first == ".noj-test" || first == ".git" || rel.ends_with(TEMP_SUFFIX)
}

fn classify(
    root: &WorkspaceRoot,
    fs: &dyn FileSystem,
    registry: &Mutex<FileRegistry>,
    rel: String,
    removed: bool,
    created: bool,
) -> Option<WorkspaceChange> {
    let abs = root.canonical().join(&rel);
    let removal = |registry: &Mutex<FileRegistry>, rel: String| {
        let mut g = registry.lock().ok()?;
        g.clear_baseline(&rel);
        Some(WorkspaceChange {
            path: rel,
            kind: ChangeKind::Removed,
            conflict: false,
        })
    };
    if removed {
        return removal(registry, rel);
    }
    if fs.is_dir(&abs) {
        return None;
    }
    // Poisoned registry: no baseline, no conflict; still emit.
    let g = registry.lock().ok();
    let baseline = g.as_ref().and_then(|g| g.baseline(&rel));
    match fs.read(&abs) {
        Ok(bytes) if baseline == Some(hash_bytes(&bytes)) => return None,
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            drop(g);
            return removal(registry, rel);
        }
        // Unreadable now: still report it so the banner appears; a later save is hash-guarded.
        Err(_) => {}
    }
    let kind = if created && baseline.is_none() {
        ChangeKind::Created
    } else {
        ChangeKind::Modified
    };
    let conflict = g.is_some_and(|g| g.is_dirty(&rel));
    Some(WorkspaceChange {
        path: rel,
        kind,
        conflict,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::StdFileSystem;
    use std::sync::mpsc;

    struct Fixture {
        _dir: tempfile::TempDir,
        root: WorkspaceRoot,
        registry: Arc<Mutex<FileRegistry>>,
        rx: mpsc::Receiver<WorkspaceChange>,
        _w: WorkspaceWatcher,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.yml"), b"one").unwrap();
        std::fs::create_dir(dir.path().join(".noj-test")).unwrap();
        let root = WorkspaceRoot::open(dir.path()).unwrap();
        let registry = Arc::new(Mutex::new(FileRegistry::default()));
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let sink: ChangeSink = Arc::new(move |c| {
            let _ = tx.lock().unwrap().send(c);
        });
        let w = WorkspaceWatcher::start(&root, Arc::new(StdFileSystem), registry.clone(), sink)
            .unwrap();
        Fixture {
            _dir: dir,
            root,
            registry,
            rx,
            _w: w,
        }
    }

    /// Drain everything that arrives within `window`.
    fn drain(f: &Fixture, window: Duration) -> Vec<WorkspaceChange> {
        let mut out = Vec::new();
        let end = std::time::Instant::now() + window;
        while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
            if let Ok(c) = f.rx.recv_timeout(left) {
                out.push(c);
            }
        }
        out
    }

    fn first_for(f: &Fixture, rel: &str) -> WorkspaceChange {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let left = end
                .checked_duration_since(std::time::Instant::now())
                .expect("timed out waiting for event");
            let c =
                f.rx.recv_timeout(left)
                    .expect("timed out waiting for event");
            if c.path == rel {
                return c;
            }
        }
    }

    #[test]
    fn external_write_is_modified_without_conflict() {
        let f = fixture();
        std::fs::write(f.root.canonical().join("a.yml"), b"two").unwrap();
        let c = first_for(&f, "a.yml");
        assert_eq!(c.kind, ChangeKind::Modified);
        assert!(!c.conflict);
    }

    struct DenyRead;
    impl FileSystem for DenyRead {
        fn read(&self, _: &std::path::Path) -> io::Result<Vec<u8>> {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
        fn create_new_synced(&self, p: &std::path::Path, b: &[u8]) -> io::Result<()> {
            StdFileSystem.create_new_synced(p, b)
        }
        fn rename(&self, a: &std::path::Path, b: &std::path::Path) -> io::Result<()> {
            StdFileSystem.rename(a, b)
        }
        fn remove_file(&self, p: &std::path::Path) -> io::Result<()> {
            StdFileSystem.remove_file(p)
        }
        fn create_dir_all(&self, p: &std::path::Path) -> io::Result<()> {
            StdFileSystem.create_dir_all(p)
        }
        fn read_dir(&self, p: &std::path::Path) -> io::Result<Vec<noj_core::DirEntryInfo>> {
            StdFileSystem.read_dir(p)
        }
        fn is_file(&self, p: &std::path::Path) -> bool {
            StdFileSystem.is_file(p)
        }
        fn is_dir(&self, p: &std::path::Path) -> bool {
            StdFileSystem.is_dir(p)
        }
    }

    #[test]
    fn unreadable_file_still_reports_modified() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.yml"), b"one").unwrap();
        let root = WorkspaceRoot::open(dir.path()).unwrap();
        let registry = Arc::new(Mutex::new(FileRegistry::default()));
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let sink: ChangeSink = Arc::new(move |c| {
            let _ = tx.lock().unwrap().send(c);
        });
        let _w = WorkspaceWatcher::start(&root, Arc::new(DenyRead), registry, sink).unwrap();
        std::fs::write(root.canonical().join("a.yml"), b"two").unwrap();
        let c = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((c.path.as_str(), c.kind), ("a.yml", ChangeKind::Modified));
    }

    #[test]
    fn dirty_file_reports_conflict() {
        let f = fixture();
        f.registry.lock().unwrap().set_dirty("a.yml", true);
        std::fs::write(f.root.canonical().join("a.yml"), b"two").unwrap();
        assert!(first_for(&f, "a.yml").conflict);
    }

    #[test]
    fn delete_is_removed() {
        let f = fixture();
        std::fs::remove_file(f.root.canonical().join("a.yml")).unwrap();
        assert_eq!(first_for(&f, "a.yml").kind, ChangeKind::Removed);
    }

    #[test]
    fn state_dir_and_temp_files_are_ignored() {
        let f = fixture();
        std::fs::write(f.root.canonical().join(".noj-test/x.db"), b"x").unwrap();
        std::fs::write(f.root.canonical().join("foo.yml.1-0.tl-tmp"), b"x").unwrap();
        assert_eq!(drain(&f, Duration::from_millis(1500)), vec![]);
    }

    #[test]
    fn own_write_matching_baseline_is_silent() {
        let f = fixture();
        f.registry
            .lock()
            .unwrap()
            .set_baseline("a.yml", hash_bytes(b"mine"));
        std::fs::write(f.root.canonical().join("a.yml"), b"mine").unwrap();
        // The one allowed fixed wait: 1500 ms = 5 debounce windows.
        assert_eq!(drain(&f, Duration::from_millis(1500)), vec![]);
    }
}
