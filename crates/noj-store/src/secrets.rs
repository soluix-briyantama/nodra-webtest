//! SecretStore implementations: OS keyring, environment variables, chain, and in-memory (E08-S01).
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use noj_core::{secret_entry_key, Secret, SecretError, SecretStore, WorkspaceId};

const KEYRING_SERVICE: &str = "noj-test";
pub const ENV_SECRET_PREFIX: &str = "NOJ_TEST_SECRET_";

/// OS-backed credential store using `keyring` (Windows Credential Manager / macOS Keychain / Linux Secret Service).
#[derive(Debug, Default)]
pub struct KeyringSecretStore;

impl KeyringSecretStore {
    pub fn new() -> Self {
        Self
    }

    fn entry(
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
    ) -> Result<keyring::Entry, SecretError> {
        let key = secret_entry_key(workspace_id, env, name);
        keyring::Entry::new(KEYRING_SERVICE, &key).map_err(map_keyring_err)
    }
}

fn map_keyring_err(e: keyring::Error) -> SecretError {
    match e {
        keyring::Error::NoStorageAccess(inner) => SecretError::Unavailable(inner.to_string()),
        keyring::Error::PlatformFailure(inner) => SecretError::Unavailable(inner.to_string()),
        other => SecretError::Io(other.to_string()),
    }
}

impl SecretStore for KeyringSecretStore {
    fn get(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
    ) -> Result<Option<Secret>, SecretError> {
        let entry = Self::entry(workspace_id, env, name)?;
        match entry.get_password() {
            Ok(pw) => Ok(Some(Secret::new(pw)?)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_keyring_err(e)),
        }
    }

    fn set(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
        value: &Secret,
    ) -> Result<(), SecretError> {
        let entry = Self::entry(workspace_id, env, name)?;
        entry.set_password(value.expose()).map_err(map_keyring_err)
    }

    fn delete(&self, workspace_id: &WorkspaceId, env: &str, name: &str) -> Result<(), SecretError> {
        let entry = Self::entry(workspace_id, env, name)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_keyring_err(e)),
        }
    }
}

/// Read-only secret store populated from `NOJ_TEST_SECRET_<UPPER_NAME>` environment variables.
#[derive(Debug, Default, Clone)]
pub struct EnvSecretStore {
    values: BTreeMap<String, Secret>,
}

impl EnvSecretStore {
    /// Captures all valid `NOJ_TEST_SECRET_*` variables from the current process environment.
    pub fn from_process_env() -> Self {
        let mut values = BTreeMap::new();
        for (k, v) in std::env::vars() {
            if let Some(rest) = k.strip_prefix(ENV_SECRET_PREFIX) {
                if !rest.is_empty() {
                    if let Ok(secret) = Secret::new(v) {
                        values.insert(rest.to_ascii_uppercase(), secret);
                    }
                }
            }
        }
        Self { values }
    }

    /// Deterministic constructor for tests and CLI harnesses.
    pub fn from_map<I, K, V>(iter: I) -> Result<Self, SecretError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let mut values = BTreeMap::new();
        for (k, v) in iter {
            let key = k.into();
            let stripped = key.strip_prefix(ENV_SECRET_PREFIX).unwrap_or(&key);
            values.insert(stripped.to_ascii_uppercase(), Secret::new(v.into())?);
        }
        Ok(Self { values })
    }
}

impl SecretStore for EnvSecretStore {
    fn get(
        &self,
        _workspace_id: &WorkspaceId,
        _env: &str,
        name: &str,
    ) -> Result<Option<Secret>, SecretError> {
        Ok(self.values.get(&name.to_ascii_uppercase()).cloned())
    }

    fn set(
        &self,
        _workspace_id: &WorkspaceId,
        _env: &str,
        _name: &str,
        _value: &Secret,
    ) -> Result<(), SecretError> {
        Err(SecretError::Unavailable(
            "environment secret store is read-only".into(),
        ))
    }

    fn delete(
        &self,
        _workspace_id: &WorkspaceId,
        _env: &str,
        _name: &str,
    ) -> Result<(), SecretError> {
        Err(SecretError::Unavailable(
            "environment secret store is read-only".into(),
        ))
    }
}

/// Layered store: `get` returns the first `Ok(Some(_))`, falling through on `None` or `Unavailable`;
/// `set` and `delete` target the primary store (`stores[0]`).
pub struct ChainSecretStore {
    stores: Vec<Arc<dyn SecretStore>>,
}

impl ChainSecretStore {
    pub fn new(stores: Vec<Arc<dyn SecretStore>>) -> Self {
        Self { stores }
    }
}

impl SecretStore for ChainSecretStore {
    fn get(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
    ) -> Result<Option<Secret>, SecretError> {
        let mut last_unavail: Option<SecretError> = None;
        for store in &self.stores {
            match store.get(workspace_id, env, name) {
                Ok(Some(s)) => return Ok(Some(s)),
                Ok(None) => {}
                Err(e @ SecretError::Unavailable(_)) => last_unavail = Some(e),
                Err(e) => return Err(e),
            }
        }
        if let Some(e) = last_unavail {
            // If every store failed with Unavailable, surface it; otherwise None.
            if self.stores.len() == 1 {
                return Err(e);
            }
        }
        Ok(None)
    }

    fn set(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
        value: &Secret,
    ) -> Result<(), SecretError> {
        let primary = self
            .stores
            .first()
            .ok_or_else(|| SecretError::Unavailable("no secret store configured".into()))?;
        primary.set(workspace_id, env, name, value)
    }

    fn delete(&self, workspace_id: &WorkspaceId, env: &str, name: &str) -> Result<(), SecretError> {
        let primary = self
            .stores
            .first()
            .ok_or_else(|| SecretError::Unavailable("no secret store configured".into()))?;
        primary.delete(workspace_id, env, name)
    }
}

/// In-memory secret store for tests and headless harnesses.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    entries: Mutex<BTreeMap<String, Secret>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemorySecretStore {
    fn get(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
    ) -> Result<Option<Secret>, SecretError> {
        let key = secret_entry_key(workspace_id, env, name);
        let guard = self
            .entries
            .lock()
            .map_err(|_| SecretError::Io("secret store mutex poisoned".into()))?;
        Ok(guard.get(&key).cloned())
    }

    fn set(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
        value: &Secret,
    ) -> Result<(), SecretError> {
        let key = secret_entry_key(workspace_id, env, name);
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| SecretError::Io("secret store mutex poisoned".into()))?;
        guard.insert(key, value.clone());
        Ok(())
    }

    fn delete(&self, workspace_id: &WorkspaceId, env: &str, name: &str) -> Result<(), SecretError> {
        let key = secret_entry_key(workspace_id, env, name);
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| SecretError::Io("secret store mutex poisoned".into()))?;
        guard.remove(&key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_core::DEFAULT_SECRET_ENV;

    fn ws() -> WorkspaceId {
        WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap()
    }

    #[test]
    fn memory_store_roundtrip() {
        let store = MemorySecretStore::new();
        let w = ws();
        assert!(!store.exists(&w, DEFAULT_SECRET_ENV, "pass").unwrap());
        let sec = Secret::new("S3cr3t!Pass".into()).unwrap();
        store.set(&w, DEFAULT_SECRET_ENV, "pass", &sec).unwrap();
        assert!(store.exists(&w, DEFAULT_SECRET_ENV, "pass").unwrap());
        assert_eq!(
            store
                .get(&w, DEFAULT_SECRET_ENV, "pass")
                .unwrap()
                .unwrap()
                .expose(),
            "S3cr3t!Pass"
        );
        store.delete(&w, DEFAULT_SECRET_ENV, "pass").unwrap();
        assert!(!store.exists(&w, DEFAULT_SECRET_ENV, "pass").unwrap());
    }

    #[test]
    fn env_store_maps_case_insensitively_and_is_read_only() {
        let store =
            EnvSecretStore::from_map([("NOJ_TEST_SECRET_ADMIN_PASS", "Abcd!1234")]).unwrap();
        let w = ws();
        assert_eq!(
            store
                .get(&w, DEFAULT_SECRET_ENV, "admin_pass")
                .unwrap()
                .unwrap()
                .expose(),
            "Abcd!1234"
        );
        assert!(store
            .set(
                &w,
                DEFAULT_SECRET_ENV,
                "admin_pass",
                &Secret::new("xxxx".into()).unwrap()
            )
            .is_err());
    }

    #[test]
    fn chain_falls_through_to_env() {
        let mem = Arc::new(MemorySecretStore::new());
        let env = Arc::new(EnvSecretStore::from_map([("ADMIN_PASS", "EnvSecret1")]).unwrap());
        let chain = ChainSecretStore::new(vec![mem.clone(), env]);
        let w = ws();
        assert_eq!(
            chain
                .get(&w, DEFAULT_SECRET_ENV, "admin_pass")
                .unwrap()
                .unwrap()
                .expose(),
            "EnvSecret1"
        );
        chain
            .set(
                &w,
                DEFAULT_SECRET_ENV,
                "admin_pass",
                &Secret::new("MemSecret2".into()).unwrap(),
            )
            .unwrap();
        assert_eq!(
            chain
                .get(&w, DEFAULT_SECRET_ENV, "admin_pass")
                .unwrap()
                .unwrap()
                .expose(),
            "MemSecret2"
        );
    }
}
