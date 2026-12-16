//! Per-file change-detection state shared by the session and the watcher.
use std::collections::HashMap;
use std::hash::Hasher;

/// Hash of the bytes last read/written (`baseline`) and whether the editor has unsaved edits.
#[derive(Debug, Default, Clone, Copy)]
struct Entry {
    baseline: Option<u64>,
    dirty: bool,
}

/// Wrapped in `Arc<Mutex<_>>` by the owner. Keys are workspace-relative `/` paths.
#[derive(Debug, Default)]
pub struct FileRegistry {
    files: HashMap<String, Entry>,
}

/// ponytail: 64-bit in-process hash for change detection only, never persisted; DefaultHasher is not stable across Rust versions; use sha2 if hashes are ever stored
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

impl FileRegistry {
    fn entry(&mut self, rel: &str) -> &mut Entry {
        self.files.entry(rel.to_owned()).or_default()
    }

    pub fn set_baseline(&mut self, rel: &str, hash: u64) {
        self.entry(rel).baseline = Some(hash);
    }

    pub fn clear_baseline(&mut self, rel: &str) {
        if let Some(e) = self.files.get_mut(rel) {
            e.baseline = None;
        }
    }

    pub fn baseline(&self, rel: &str) -> Option<u64> {
        self.files.get(rel).and_then(|e| e.baseline)
    }

    pub fn set_dirty(&mut self, rel: &str, dirty: bool) {
        self.entry(rel).dirty = dirty;
    }

    pub fn is_dirty(&self, rel: &str) -> bool {
        self.files.get(rel).is_some_and(|e| e.dirty)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn baseline_and_dirty_are_independent_per_path() {
        let mut r = FileRegistry::default();
        assert_eq!(r.baseline("a"), None);
        assert!(!r.is_dirty("a"));
        r.set_baseline("a", 7);
        r.set_dirty("b", true);
        assert_eq!(r.baseline("a"), Some(7));
        assert!(!r.is_dirty("a"));
        assert!(r.is_dirty("b"));
        assert_eq!(r.baseline("b"), None);
        r.clear_baseline("a");
        assert_eq!(r.baseline("a"), None);
        r.set_dirty("b", false);
        assert!(!r.is_dirty("b"));
    }

    #[test]
    fn hash_differs_on_content_and_is_deterministic() {
        assert_eq!(hash_bytes(b"x"), hash_bytes(b"x"));
        assert_ne!(hash_bytes(b"x"), hash_bytes(b"y"));
    }
}
