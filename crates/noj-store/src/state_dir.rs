//! The `.noj-test/` state folder (git-ignored SQLite and run artifacts).
use crate::{atomic_write, StoreError, WorkspaceRoot};
use std::path::PathBuf;
use noj_core::FileSystem;

pub const STATE_DIR: &str = ".noj-test";
const GITIGNORE: &str = ".gitignore";

/// Creates `.noj-test/` and, only if absent, `.noj-test/.gitignore` (`*\n`).
pub fn ensure_state_dir(fs: &dyn FileSystem, root: &WorkspaceRoot) -> Result<PathBuf, StoreError> {
    // `resolve` rejects a `.noj-test` link/junction that escapes the root (SEC-59/60).
    let dir = root.resolve(STATE_DIR)?.abs().to_path_buf();
    fs.create_dir_all(&dir)
        .map_err(|e| StoreError::io(&dir, e))?;
    let ignore = root
        .resolve(&format!("{STATE_DIR}/{GITIGNORE}"))?
        .abs()
        .to_path_buf();
    if !fs.is_file(&ignore) {
        atomic_write(fs, &ignore, b"*\n")?;
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StdFileSystem;

    #[test]
    fn creates_dir_and_gitignore_once_and_keeps_custom() {
        let t = tempfile::tempdir().unwrap();
        let root = WorkspaceRoot::open(t.path()).unwrap();
        let dir = ensure_state_dir(&StdFileSystem, &root).unwrap();
        assert_eq!(std::fs::read(dir.join(".gitignore")).unwrap(), b"*\n");
        ensure_state_dir(&StdFileSystem, &root).unwrap();
        assert_eq!(std::fs::read(dir.join(".gitignore")).unwrap(), b"*\n");
        std::fs::write(dir.join(".gitignore"), "custom\n").unwrap();
        ensure_state_dir(&StdFileSystem, &root).unwrap();
        assert_eq!(std::fs::read(dir.join(".gitignore")).unwrap(), b"custom\n");
    }
}
