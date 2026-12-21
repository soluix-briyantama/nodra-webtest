//! Workspace trust store for restricted mode (R14.4, SEC-54, SEC-55, SEC-56).
//! Stored in the app data directory (never inside the workspace), keyed by
//! canonical workspace root path and the hash of all script steps.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use noj_core::testcase::ActionKind;
use noj_core::FileSystem;
use serde::{Deserialize, Serialize};

use crate::atomic::atomic_write;
use crate::error::StoreError;
use crate::registry::hash_bytes;
use crate::session::OpenWorkspace;

const FILE_NAME: &str = "workspace-trust.json";
const SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptLocation {
    pub test_path: String,
    pub step_id: String,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptScan {
    pub locations: Vec<ScriptLocation>,
    /// Empty when `locations` is empty; otherwise a hex hash over every script step's path, id, and body.
    pub fingerprint: String,
}

impl ScriptScan {
    pub fn has_scripts(&self) -> bool {
        !self.locations.is_empty()
    }
}

/// Scans every readable test in `ws` for `ActionKind::Script` steps (SEC-54, SEC-55, SEC-56).
pub fn scan_workspace_scripts(ws: &mut OpenWorkspace) -> ScriptScan {
    let mut locations = Vec::new();
    let mut material = String::new();

    if let Ok(mut tests) = ws.list_tests() {
        tests.sort_by(|a, b| a.path.cmp(&b.path));
        for summary in tests {
            if let Ok(view) = ws.read_test(&summary.path) {
                if let Some(test) = view.test {
                    for step in &test.steps {
                        if step.action == ActionKind::Script {
                            let code = step.value.as_deref().unwrap_or_default();
                            let preview: String = code
                                .lines()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .unwrap_or("(empty script)")
                                .chars()
                                .take(80)
                                .collect();
                            material.push_str(&summary.path);
                            material.push('\0');
                            material.push_str(&step.id);
                            material.push('\0');
                            material.push_str(code);
                            material.push('\0');
                            if let Ok(opts) = serde_json::to_string(&step.options) {
                                material.push_str(&opts);
                                material.push('\0');
                            }
                            locations.push(ScriptLocation {
                                test_path: summary.path.clone(),
                                step_id: step.id.clone(),
                                preview,
                            });
                        }
                    }
                }
            }
        }
    }

    let fingerprint = if locations.is_empty() {
        String::new()
    } else {
        format!("{:016x}", hash_bytes(material.as_bytes()))
    };
    ScriptScan {
        locations,
        fingerprint,
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrustFile {
    schema_version: u32,
    /// canonical workspace path -> trusted script fingerprint
    trusted: BTreeMap<String, String>,
}

pub struct WorkspaceTrustStore {
    fs: Arc<dyn FileSystem>,
    file: PathBuf,
}

impl WorkspaceTrustStore {
    pub fn new(fs: Arc<dyn FileSystem>, app_data_dir: &Path) -> Self {
        Self {
            fs,
            file: app_data_dir.join(FILE_NAME),
        }
    }

    fn load(&self) -> Result<TrustFile, StoreError> {
        match self.fs.read(&self.file) {
            Ok(bytes) => match serde_json::from_slice::<TrustFile>(&bytes) {
                Ok(f) if f.schema_version == SCHEMA => Ok(f),
                _ => Ok(TrustFile {
                    schema_version: SCHEMA,
                    trusted: BTreeMap::new(),
                }),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(TrustFile {
                schema_version: SCHEMA,
                trusted: BTreeMap::new(),
            }),
            Err(e) => Err(StoreError::Io {
                path: self.file.clone(),
                source: e,
            }),
        }
    }

    fn save(&self, file: &TrustFile) -> Result<(), StoreError> {
        if let Some(parent) = self.file.parent() {
            self.fs.create_dir_all(parent).map_err(|e| StoreError::Io {
                path: parent.to_path_buf(),
                source: e,
            })?;
        }
        let body = serde_json::to_string_pretty(file)
            .map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
        atomic_write(&*self.fs, &self.file, body.as_bytes())
    }

    /// True if the workspace has no scripts OR its current script fingerprint matches the trusted record.
    pub fn is_trusted(&self, canonical_root: &Path, scan: &ScriptScan) -> bool {
        if !scan.has_scripts() {
            return true;
        }
        let key = canonical_root.to_string_lossy();
        self.load()
            .ok()
            .and_then(|f| f.trusted.get(key.as_ref()).cloned())
            .is_some_and(|fp| fp == scan.fingerprint)
    }

    /// Records trust for `canonical_root` at the current script `fingerprint`.
    pub fn trust(&self, canonical_root: &Path, fingerprint: &str) -> Result<(), StoreError> {
        let mut f = self.load()?;
        f.schema_version = SCHEMA;
        f.trusted.insert(
            canonical_root.to_string_lossy().into_owned(),
            fingerprint.to_owned(),
        );
        self.save(&f)
    }

    /// Revokes trust for `canonical_root`.
    pub fn revoke(&self, canonical_root: &Path) -> Result<(), StoreError> {
        let mut f = self.load()?;
        f.trusted.remove(canonical_root.to_string_lossy().as_ref());
        self.save(&f)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::StdFileSystem;

    #[test]
    fn trust_requires_matching_fingerprint_and_drops_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = WorkspaceTrustStore::new(Arc::new(StdFileSystem), dir.path());
        let ws = Path::new("/tmp/my-ws");
        let empty = ScriptScan {
            locations: vec![],
            fingerprint: String::new(),
        };
        assert!(store.is_trusted(ws, &empty));

        let s1 = ScriptScan {
            locations: vec![ScriptLocation {
                test_path: "tests/a.yml".into(),
                step_id: "s1".into(),
                preview: "vars.set('x', '1')".into(),
            }],
            fingerprint: "fp-1".into(),
        };
        assert!(!store.is_trusted(ws, &s1));

        store.trust(ws, &s1.fingerprint).unwrap();
        assert!(store.is_trusted(ws, &s1));

        // External edit changes script fingerprint -> trust dropped (SEC-55)
        let s2 = ScriptScan {
            fingerprint: "fp-2".into(),
            ..s1.clone()
        };
        assert!(!store.is_trusted(ws, &s2));

        store.revoke(ws).unwrap();
        assert!(!store.is_trusted(ws, &s1));
    }
}
