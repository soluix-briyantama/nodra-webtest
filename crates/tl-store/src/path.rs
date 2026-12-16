//! Workspace-confined paths (SEC-59..61).
use crate::StoreError;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct WorkspaceRoot {
    canonical: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspacePath {
    rel: String,
    abs: PathBuf,
}

impl WorkspacePath {
    /// `/`-separated, no leading slash.
    pub fn rel(&self) -> &str {
        &self.rel
    }
    pub fn abs(&self) -> &Path {
        &self.abs
    }
}

fn bad(rel: &str, reason: &'static str) -> StoreError {
    StoreError::InvalidPath {
        path: rel.to_owned(),
        reason,
    }
}

/// `\\?\C:\x` -> `C:\x`; `\\?\UNC\..` is kept.
fn strip_verbatim(s: &str) -> &str {
    match s.strip_prefix(r"\\?\") {
        Some(r) if r.as_bytes().get(1) == Some(&b':') => r,
        _ => s,
    }
}

fn is_reserved(component: &str) -> bool {
    let stem = component
        .trim_end_matches(['.', ' '])
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ' '])
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

impl WorkspaceRoot {
    pub fn open(fs_path: &Path) -> Result<Self, StoreError> {
        let canonical = std::fs::canonicalize(fs_path).map_err(|_| StoreError::NotAWorkspace {
            path: fs_path.to_owned(),
        })?;
        if !canonical.is_dir() {
            return Err(StoreError::NotAWorkspace {
                path: fs_path.to_owned(),
            });
        }
        Ok(Self { canonical })
    }

    pub fn canonical(&self) -> &Path {
        &self.canonical
    }

    pub fn display_string(&self) -> String {
        strip_verbatim(&self.canonical.to_string_lossy()).to_owned()
    }

    pub fn resolve(&self, rel: &str) -> Result<WorkspacePath, StoreError> {
        if rel.is_empty() {
            return Err(bad(rel, "empty path"));
        }
        if rel.contains('\0') {
            return Err(bad(rel, "NUL byte"));
        }
        if rel.starts_with(r"\\") || rel.starts_with("//") {
            return Err(bad(rel, "UNC path"));
        }
        if rel.starts_with('/') || rel.starts_with('\\') {
            return Err(bad(rel, "absolute path"));
        }
        let b = rel.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return Err(bad(rel, "drive letter"));
        }
        let mut parts = Vec::new();
        for c in rel.split(['/', '\\']) {
            match c {
                "" | "." => continue,
                ".." => return Err(bad(rel, "parent traversal")),
                _ if c.contains(':') => return Err(bad(rel, "colon in component")),
                _ if c.contains(['<', '>', '"', '|', '?', '*']) => {
                    return Err(bad(rel, "illegal character in component"))
                }
                _ if c.ends_with(['.', ' ']) => {
                    return Err(bad(rel, "trailing dot or space in component"))
                }
                _ if is_reserved(c) => return Err(bad(rel, "reserved device name")),
                _ => parts.push(c),
            }
        }
        if parts.is_empty() {
            return Err(bad(rel, "empty path"));
        }
        let abs = parts.iter().fold(self.canonical.clone(), |p, c| p.join(c));
        // Nearest existing ancestor (symlink_metadata so dangling links count) must stay inside the root.
        for a in abs.ancestors() {
            if std::fs::symlink_metadata(a).is_ok() {
                let real = std::fs::canonicalize(a).map_err(|_| bad(rel, "unresolvable path"))?;
                if !real.starts_with(&self.canonical) {
                    return Err(bad(rel, "escapes workspace"));
                }
                break;
            }
        }
        Ok(WorkspacePath {
            rel: parts.join("/"),
            abs,
        })
    }

    /// `None` when `abs` is outside the root. Tolerates a missing/present verbatim prefix.
    pub fn relativize(&self, abs: &Path) -> Option<WorkspacePath> {
        let root = PathBuf::from(strip_verbatim(&self.canonical.to_string_lossy()));
        let given = PathBuf::from(strip_verbatim(&abs.to_string_lossy()));
        let rest = given.strip_prefix(&root).ok()?;
        let rel: Vec<_> = rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect();
        if rel.is_empty() {
            return None;
        }
        Some(WorkspacePath {
            rel: rel.join("/"),
            abs: self.canonical.join(rest),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> (tempfile::TempDir, WorkspaceRoot) {
        let d = tempfile::tempdir().unwrap();
        let r = WorkspaceRoot::open(d.path()).unwrap();
        (d, r)
    }

    fn reason(r: &WorkspaceRoot, p: &str) -> &'static str {
        match r.resolve(p) {
            Err(StoreError::InvalidPath { reason, .. }) => reason,
            other => panic!("expected InvalidPath for {p:?}, got {other:?}"),
        }
    }

    #[test]
    fn rejects_each_class() {
        let (_d, r) = root();
        let cases = [
            ("", "empty path"),
            ("a\0b", "NUL byte"),
            ("/etc/x", "absolute path"),
            ("C:foo", "drive letter"),
            (r"\\srv\share", "UNC path"),
            ("//srv/share", "UNC path"),
            ("a/../b", "parent traversal"),
            ("a/b.txt:stream", "colon in component"),
            ("tests/con.yml", "reserved device name"),
            (r"tests\LPT1", "reserved device name"),
            ("tests/con .yml", "reserved device name"),
            ("tests/nul.", "trailing dot or space in component"),
            ("tests/a.yml ", "trailing dot or space in component"),
            ("tests/a?.yml", "illegal character in component"),
            ("tests/a*b", "illegal character in component"),
        ];
        for (p, why) in cases {
            assert_eq!(reason(&r, p), why, "{p:?}");
        }
    }

    #[test]
    fn missing_file_ok_and_backslash_normalized() {
        let (_d, r) = root();
        assert_eq!(r.resolve("tests/a.yml").unwrap().rel(), "tests/a.yml");
        assert_eq!(r.resolve("tests/ok.yml").unwrap().rel(), "tests/ok.yml");
        assert_eq!(r.resolve(r"tests\a.yml").unwrap().rel(), "tests/a.yml");
    }

    #[test]
    fn relativize_inside_and_outside() {
        let (d, r) = root();
        let inside = r.canonical().join("tests").join("a.yml");
        assert_eq!(r.relativize(&inside).unwrap().rel(), "tests/a.yml");
        let other = tempfile::tempdir().unwrap();
        assert!(r.relativize(other.path()).is_none());
        drop(d);
    }

    #[test]
    fn display_string_strips_verbatim_drive() {
        assert_eq!(strip_verbatim(r"\\?\C:\x"), r"C:\x");
        assert_eq!(strip_verbatim(r"\\?\UNC\h\s"), r"\\?\UNC\h\s");
    }

    #[test]
    fn symlink_escape_rejected() {
        let (_d, r) = root();
        let outside = tempfile::tempdir().unwrap();
        let link = r.canonical().join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_dir(outside.path(), &link).is_err() {
            return; // no symlink privilege on this machine
        }
        assert_eq!(reason(&r, "link/new.yml"), "escapes workspace");
        assert_eq!(reason(&r, "link"), "escapes workspace");
    }
}
