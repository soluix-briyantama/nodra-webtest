//! The `.testlite/` state folder (git-ignored SQLite and run artifacts).
use crate::{atomic_write, StoreError, WorkspaceRoot};
use std::path::PathBuf;
use tl_core::FileSystem;

pub const STATE_DIR: &str = ".testlite";
const GITIGNORE: &str = ".gitignore";

/// Creates `.testlite/` and, only if absent, `.testlite/.gitignore` (`*\n`).
pub fn ensure_state_dir(fs: &dyn FileSystem, root: &WorkspaceRoot) -> Result<PathBuf, StoreError> {
    let dir = root.canonical().join(STATE_DIR);
    fs.create_dir_all(&dir)
        .map_err(|e| StoreError::io(&dir, e))?;
    let ignore = dir.join(GITIGNORE);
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
