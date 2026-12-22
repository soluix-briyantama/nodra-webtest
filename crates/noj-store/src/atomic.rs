//! Atomic file replacement: temp file in the same folder, fsync, rename.
use crate::StoreError;
use noj_core::FileSystem;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub const TEMP_SUFFIX: &str = ".tl-tmp";
const SKIP_DIRS: [&str; 3] = [".git", ".noj-test", "node_modules"];
static COUNTER: AtomicU64 = AtomicU64::new(0);

// ponytail: no parent-directory fsync after rename; power loss can revert to the old file, never a half file; add dir fsync if durability is revisited.
pub fn atomic_write(fs: &dyn FileSystem, target: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs.create_dir_all(parent)
            .map_err(|e| StoreError::io(parent, e))?;
    }
    let name = target
        .file_name()
        .ok_or_else(|| StoreError::InvalidArgument("target has no file name".into()))?
        .to_string_lossy();
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = target.with_file_name(format!(".{name}.{}-{n}{TEMP_SUFFIX}", std::process::id()));
    let result = fs
        .create_new_synced(&tmp, bytes)
        .and_then(|()| fs.rename(&tmp, target));
    if let Err(e) = result {
        // Best effort: the original error matters more than a leftover temp, which `clean_stale_temps` removes later.
        let _ = fs.remove_file(&tmp);
        return Err(StoreError::io(target, e));
    }
    Ok(())
}

/// True only for names `atomic_write` produces: `.<name>.<digits>-<digits>.tl-tmp`.
fn is_our_temp(name: &str) -> bool {
    let Some(stem) = name
        .strip_prefix('.')
        .and_then(|n| n.strip_suffix(TEMP_SUFFIX))
    else {
        return false;
    };
    let Some((base, tag)) = stem.rsplit_once('.') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    !base.is_empty()
        && tag
            .split_once('-')
            .is_some_and(|(a, b)| digits(a) && digits(b))
}

/// Best effort: a file that cannot be removed (locked, another process's live temp) is skipped.
pub fn clean_stale_temps(fs: &dyn FileSystem, root: &Path) -> Result<usize, StoreError> {
    let mut count = 0;
    for e in fs.read_dir(root).map_err(|e| StoreError::io(root, e))? {
        let p = root.join(&e.name);
        if e.is_dir {
            if !SKIP_DIRS.contains(&e.name.as_str()) {
                count += clean_stale_temps(fs, &p)?;
            }
        } else if is_our_temp(&e.name) && fs.remove_file(&p).is_ok() {
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StdFileSystem;
    use noj_core::DirEntryInfo;
    use std::io;
    use std::path::{Path, PathBuf};

    #[derive(Default)]
    struct FaultFs {
        fail_create_after_write: bool,
        fail_rename: bool,
        fail_remove: bool,
    }

    impl FileSystem for FaultFs {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            StdFileSystem.read(p)
        }
        fn create_new_synced(&self, p: &Path, b: &[u8]) -> io::Result<()> {
            StdFileSystem.create_new_synced(p, b)?;
            if self.fail_create_after_write {
                return Err(io::Error::other("injected create"));
            }
            Ok(())
        }
        fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
            if self.fail_rename {
                return Err(io::Error::other("injected rename"));
            }
            StdFileSystem.rename(a, b)
        }
        fn remove_file(&self, p: &Path) -> io::Result<()> {
            if self.fail_remove {
                return Err(io::Error::other("injected remove"));
            }
            StdFileSystem.remove_file(p)
        }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            StdFileSystem.create_dir_all(p)
        }
        fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntryInfo>> {
            StdFileSystem.read_dir(p)
        }
        fn is_file(&self, p: &Path) -> bool {
            StdFileSystem.is_file(p)
        }
        fn is_dir(&self, p: &Path) -> bool {
            StdFileSystem.is_dir(p)
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let t = d.path().join("x.yml");
        std::fs::write(&t, b"old").unwrap();
        (d, t)
    }

    #[test]
    fn success_replaces() {
        let (d, t) = setup();
        atomic_write(&StdFileSystem, &t, b"new").unwrap();
        assert_eq!(std::fs::read(&t).unwrap(), b"new");
        assert_eq!(names(d.path()), ["x.yml"]);
    }

    #[test]
    fn creates_missing_parent_folders() {
        let d = tempfile::tempdir().unwrap();
        let t = d.path().join("tests").join("auth").join("login.yml");
        atomic_write(&StdFileSystem, &t, b"new").unwrap();
        assert_eq!(std::fs::read(&t).unwrap(), b"new");
    }

    #[test]
    fn rename_failure_keeps_old() {
        let (d, t) = setup();
        let fs = FaultFs {
            fail_rename: true,
            ..Default::default()
        };
        assert!(atomic_write(&fs, &t, b"new").is_err());
        assert_eq!(std::fs::read(&t).unwrap(), b"old");
        assert_eq!(names(d.path()), ["x.yml"]);
    }

    #[test]
    fn create_failure_keeps_old() {
        let (d, t) = setup();
        let fs = FaultFs {
            fail_create_after_write: true,
            ..Default::default()
        };
        assert!(atomic_write(&fs, &t, b"new").is_err());
        assert_eq!(std::fs::read(&t).unwrap(), b"old");
        assert_eq!(names(d.path()), ["x.yml"]);
    }

    #[test]
    fn cleans_residue_in_subfolder() {
        let (d, t) = setup();
        let sub = d.path().join("tests");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join(".x.yml.1-0.tl-tmp"), b"half").unwrap();
        assert_eq!(clean_stale_temps(&StdFileSystem, d.path()).unwrap(), 1);
        assert!(names(&sub).is_empty());
        assert_eq!(std::fs::read(&t).unwrap(), b"old");
    }

    #[test]
    fn keeps_foreign_tl_tmp_files() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("tests");
        std::fs::create_dir(&sub).unwrap();
        for n in [
            "notes.tl-tmp",
            ".x.yml.tl-tmp",
            ".x.yml.a-b.tl-tmp",
            "x.yml.1-0.tl-tmp",
        ] {
            std::fs::write(sub.join(n), b"mine").unwrap();
        }
        std::fs::write(sub.join(".x.yml.1-0.tl-tmp"), b"half").unwrap();
        assert_eq!(clean_stale_temps(&StdFileSystem, d.path()).unwrap(), 1);
        assert_eq!(names(&sub).len(), 4);
        assert!(!sub.join(".x.yml.1-0.tl-tmp").exists());
    }

    #[test]
    fn remove_failure_does_not_abort_cleanup() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(".x.yml.1-0.tl-tmp"), b"half").unwrap();
        let fs = FaultFs {
            fail_remove: true,
            ..Default::default()
        };
        assert_eq!(clean_stale_temps(&fs, d.path()).unwrap(), 0);
    }

    #[test]
    fn skips_state_and_git() {
        let d = tempfile::tempdir().unwrap();
        for dir in [".noj-test", ".git"] {
            std::fs::create_dir(d.path().join(dir)).unwrap();
            std::fs::write(d.path().join(dir).join("a.tl-tmp"), b"x").unwrap();
        }
        assert_eq!(clean_stale_temps(&StdFileSystem, d.path()).unwrap(), 0);
        assert_eq!(names(&d.path().join(".git")), ["a.tl-tmp"]);
        assert_eq!(names(&d.path().join(".noj-test")), ["a.tl-tmp"]);
    }
}
