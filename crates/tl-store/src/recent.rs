//! Recent-workspaces list, stored as JSON in the app data dir.
//! Only the desktop shell uses this type; the CLI never reads or writes it.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tl_core::{format_utc_millis, Clock, FileSystem};

use crate::atomic::atomic_write;
use crate::error::StoreError;
use crate::manifest::MANIFEST_FILE;
const FILE_NAME: &str = "recent-workspaces.json";
const SCHEMA: u32 = 1;
// ponytail: cap 10 is a proposal, make it a setting if users ask
const CAP: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentEntry {
    pub path: String,
    pub name: String,
    pub last_opened_at: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecentFile {
    schema_version: u32,
    entries: Vec<RecentEntry>,
}

pub struct RecentWorkspaces {
    fs: Arc<dyn FileSystem>,
    clock: Arc<dyn Clock>,
    file: PathBuf,
}

fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

impl RecentWorkspaces {
    pub fn new(fs: Arc<dyn FileSystem>, clock: Arc<dyn Clock>, dir: &Path) -> Self {
        Self {
            fs,
            clock,
            file: dir.join(FILE_NAME),
        }
    }

    /// Missing, unparsable or other-version file reads as empty.
    // ponytail: recents are disposable (R1.2), corrupt file treated as empty; keep a .bak if users complain
    fn load(&self) -> Result<Vec<RecentEntry>, StoreError> {
        let bytes = match self.fs.read(&self.file) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(StoreError::io(&self.file, e)),
        };
        Ok(match serde_json::from_slice::<RecentFile>(&bytes) {
            // ponytail: a recents file written by a newer build is treated as empty and overwritten on the next record; keep a .bak if downgrades matter
            Ok(f) if f.schema_version == SCHEMA => f.entries,
            _ => Vec::new(),
        })
    }

    fn save(&self, entries: Vec<RecentEntry>) -> Result<(), StoreError> {
        let mut text = serde_json::to_string_pretty(&RecentFile {
            schema_version: SCHEMA,
            entries,
        })
        .map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
        text.push('\n');
        atomic_write(self.fs.as_ref(), &self.file, text.as_bytes())
    }

    pub fn record(&self, display_path: &str, name: &str) -> Result<(), StoreError> {
        if let Some(dir) = self.file.parent() {
            self.fs
                .create_dir_all(dir)
                .map_err(|e| StoreError::io(dir, e))?;
        }
        let mut entries = self.load()?;
        entries.retain(|e| !same_path(&e.path, display_path));
        entries.insert(
            0,
            RecentEntry {
                path: display_path.to_owned(),
                name: name.to_owned(),
                last_opened_at: format_utc_millis(self.clock.now_utc_millis()),
            },
        );
        entries.truncate(CAP);
        self.save(entries)
    }

    pub fn list(&self) -> Result<Vec<RecentEntry>, StoreError> {
        let mut entries = self.load()?;
        let before = entries.len();
        entries.retain(|e| self.fs.is_file(&Path::new(&e.path).join(MANIFEST_FILE)));
        if entries.len() != before {
            // Recents are disposable: a failed prune is retried on the next list.
            let _ = self.save(entries.clone());
        }
        Ok(entries)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::StdFileSystem;
    use std::sync::atomic::{AtomicI64, Ordering};

    struct ManualClock {
        ms: AtomicI64,
    }
    impl Clock for ManualClock {
        fn now_utc_millis(&self) -> i64 {
            self.ms.load(Ordering::SeqCst)
        }
    }

    fn setup(dir: &Path) -> (RecentWorkspaces, Arc<ManualClock>) {
        let clock = Arc::new(ManualClock {
            ms: AtomicI64::new(0),
        });
        let r = RecentWorkspaces::new(Arc::new(StdFileSystem), clock.clone(), &dir.join("app"));
        (r, clock)
    }

    fn ws(dir: &Path, n: usize) -> String {
        let p = dir.join(format!("w{n}"));
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join(MANIFEST_FILE), "x").unwrap();
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn cap_and_order() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = setup(t.path());
        let paths: Vec<_> = (0..11).map(|i| ws(t.path(), i)).collect();
        for p in &paths {
            r.record(p, "n").unwrap();
        }
        let l = r.list().unwrap();
        assert_eq!(l.len(), 10);
        assert_eq!(l[0].path, paths[10]);
        assert_eq!(l[9].path, paths[1]);
    }

    #[test]
    fn rerecord_moves_front() {
        let t = tempfile::tempdir().unwrap();
        let (r, clock) = setup(t.path());
        let (a, b) = (ws(t.path(), 0), ws(t.path(), 1));
        r.record(&a, "a").unwrap();
        r.record(&b, "b").unwrap();
        clock.ms.store(1_000, Ordering::SeqCst);
        r.record(&a, "a2").unwrap();
        let l = r.list().unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].path.as_str(), l[0].name.as_str()), (a.as_str(), "a2"));
        assert_eq!(l[0].last_opened_at, "1970-01-01T00:00:01.000Z");
    }

    #[test]
    fn list_prunes_missing_and_persists() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = setup(t.path());
        let (a, b) = (ws(t.path(), 0), ws(t.path(), 1));
        r.record(&a, "a").unwrap();
        r.record(&b, "b").unwrap();
        std::fs::remove_file(Path::new(&a).join(MANIFEST_FILE)).unwrap();
        assert_eq!(r.list().unwrap().len(), 1);
        assert_eq!(r.load().unwrap().len(), 1);
    }

    struct NoRename;
    impl FileSystem for NoRename {
        fn read(&self, p: &Path) -> std::io::Result<Vec<u8>> {
            StdFileSystem.read(p)
        }
        fn create_new_synced(&self, p: &Path, b: &[u8]) -> std::io::Result<()> {
            StdFileSystem.create_new_synced(p, b)
        }
        fn rename(&self, _: &Path, _: &Path) -> std::io::Result<()> {
            Err(std::io::Error::other("no rename"))
        }
        fn remove_file(&self, p: &Path) -> std::io::Result<()> {
            StdFileSystem.remove_file(p)
        }
        fn create_dir_all(&self, p: &Path) -> std::io::Result<()> {
            StdFileSystem.create_dir_all(p)
        }
        fn read_dir(&self, p: &Path) -> std::io::Result<Vec<tl_core::DirEntryInfo>> {
            StdFileSystem.read_dir(p)
        }
        fn is_file(&self, p: &Path) -> bool {
            StdFileSystem.is_file(p)
        }
        fn is_dir(&self, p: &Path) -> bool {
            StdFileSystem.is_dir(p)
        }
    }

    #[test]
    fn list_survives_failed_prune() {
        let t = tempfile::tempdir().unwrap();
        let (r, clock) = setup(t.path());
        let (a, b) = (ws(t.path(), 0), ws(t.path(), 1));
        r.record(&a, "a").unwrap();
        r.record(&b, "b").unwrap();
        std::fs::remove_file(Path::new(&a).join(MANIFEST_FILE)).unwrap();
        let bad = RecentWorkspaces::new(Arc::new(NoRename), clock, &t.path().join("app"));
        let l = bad.list().unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].path, b);
    }

    #[test]
    fn corrupt_and_missing_are_empty() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = setup(t.path());
        assert!(r.list().unwrap().is_empty());
        std::fs::create_dir_all(t.path().join("app")).unwrap();
        std::fs::write(&r.file, "{not json").unwrap();
        assert!(r.list().unwrap().is_empty());
        assert_eq!(std::fs::read(&r.file).unwrap(), b"{not json");
        r.record(&ws(t.path(), 0), "n").unwrap();
        assert_eq!(r.list().unwrap().len(), 1);
    }
}
