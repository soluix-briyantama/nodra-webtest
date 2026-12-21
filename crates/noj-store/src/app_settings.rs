//! Application-wide settings, stored as JSON in the app data dir.
//! Only the desktop shell uses this type; the CLI never reads or writes it.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use noj_core::FileSystem;
use serde::{Deserialize, Serialize};

use crate::atomic::atomic_write;
use crate::error::StoreError;

const FILE_NAME: &str = "app-settings.json";
const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// SEC-89: update checks are opt-in.
    pub update_check: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsFile {
    schema_version: u32,
    settings: AppSettings,
}

pub struct AppSettingsStore {
    fs: Arc<dyn FileSystem>,
    file: PathBuf,
}

impl AppSettingsStore {
    pub fn new(fs: Arc<dyn FileSystem>, dir: &Path) -> Self {
        Self {
            fs,
            file: dir.join(FILE_NAME),
        }
    }

    /// Missing, unparsable or other-version file reads as default.
    fn load(&self) -> Result<AppSettings, StoreError> {
        let bytes = match self.fs.read(&self.file) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(AppSettings::default()),
            Err(e) => return Err(StoreError::io(&self.file, e)),
        };
        Ok(match serde_json::from_slice::<SettingsFile>(&bytes) {
            Ok(f) if f.schema_version == SCHEMA => f.settings,
            _ => AppSettings::default(),
        })
    }

    fn save(&self, settings: AppSettings) -> Result<(), StoreError> {
        let mut text = serde_json::to_string_pretty(&SettingsFile {
            schema_version: SCHEMA,
            settings,
        })
        .map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
        text.push('\n');
        if let Some(dir) = self.file.parent() {
            self.fs
                .create_dir_all(dir)
                .map_err(|e| StoreError::io(dir, e))?;
        }
        atomic_write(self.fs.as_ref(), &self.file, text.as_bytes())
    }

    pub fn get(&self) -> Result<AppSettings, StoreError> {
        self.load()
    }

    pub fn set_update_check(&self, enabled: bool) -> Result<(), StoreError> {
        let mut settings = self.load()?;
        settings.update_check = enabled;
        self.save(settings)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::StdFileSystem;

    fn setup(dir: &Path) -> AppSettingsStore {
        AppSettingsStore::new(Arc::new(StdFileSystem), &dir.join("app"))
    }

    #[test]
    fn missing_file_reads_as_default_off() {
        let dir = tempfile::tempdir().unwrap();
        let store = setup(dir.path());
        assert!(!store.get().unwrap().update_check);
    }

    #[test]
    fn set_then_get() {
        let dir = tempfile::tempdir().unwrap();
        let store = setup(dir.path());
        store.set_update_check(true).unwrap();
        assert!(store.get().unwrap().update_check);
        store.set_update_check(false).unwrap();
        assert!(!store.get().unwrap().update_check);
    }

    #[test]
    fn corrupt_file_reads_as_default_off() {
        let dir = tempfile::tempdir().unwrap();
        let store = setup(dir.path());
        std::fs::create_dir_all(dir.path().join("app")).unwrap();
        std::fs::write(dir.path().join("app").join(FILE_NAME), b"{nope").unwrap();
        assert!(!store.get().unwrap().update_check);
        store.set_update_check(true).unwrap();
        assert!(store.get().unwrap().update_check);
    }
}
