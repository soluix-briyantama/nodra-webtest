//! Secret value wrapper, naming rules, and masking constants (E08-S01, SEC-33..SEC-40).
use std::fmt;

use zeroize::Zeroizing;

use crate::ids::WorkspaceId;

/// Fixed mask string; never length-preserving (SEC-35).
pub const SECRET_MASK: &str = "******";

/// Minimum secret length in Unicode scalar values (SEC-36).
pub const SECRET_MIN_LEN: usize = 4;

/// Default environment segment in Fase 1B before E08-S03 adds `environments/*.yml`.
pub const DEFAULT_SECRET_ENV: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    #[error("secret value must be at least {min} characters")]
    TooShort { min: usize },
    #[error("invalid secret name '{0}': use ASCII letters, digits, and '_' starting with a letter or '_'")]
    InvalidName(String),
    #[error("secret store unavailable: {0}")]
    Unavailable(String),
    #[error("secret store error: {0}")]
    Io(String),
}

/// Validates a secret variable name (`[A-Za-z_][A-Za-z0-9_]*`).
pub fn validate_secret_name(name: &str) -> Result<(), SecretError> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(SecretError::InvalidName(name.to_string()));
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(SecretError::InvalidName(name.to_string()));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(SecretError::InvalidName(name.to_string()));
    }
    Ok(())
}

/// Canonical OS credential store key (`testlite/<workspaceId>/<env>/<name>`, SEC-33).
pub fn secret_entry_key(workspace_id: &WorkspaceId, env: &str, name: &str) -> String {
    format!("testlite/{workspace_id}/{env}/{name}")
}

/// In-memory secret value; zeroized on drop, never serialized, never printed (SEC-40).
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(value: String) -> Result<Self, SecretError> {
        if value.chars().count() < SECRET_MIN_LEN {
            return Err(SecretError::TooShort {
                min: SECRET_MIN_LEN,
            });
        }
        Ok(Self(Zeroizing::new(value)))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(SECRET_MASK)
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(SECRET_MASK)
    }
}

/// No-op `SecretStore` that never holds any secret (useful for tests and headless stubs).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSecrets;

impl crate::ports::SecretStore for NoSecrets {
    fn get(
        &self,
        _workspace_id: &WorkspaceId,
        _env: &str,
        _name: &str,
    ) -> Result<Option<Secret>, SecretError> {
        Ok(None)
    }

    fn set(
        &self,
        _workspace_id: &WorkspaceId,
        _env: &str,
        _name: &str,
        _value: &Secret,
    ) -> Result<(), SecretError> {
        Err(SecretError::Unavailable(
            "no secret store configured".into(),
        ))
    }

    fn delete(
        &self,
        _workspace_id: &WorkspaceId,
        _env: &str,
        _name: &str,
    ) -> Result<(), SecretError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_redacts_debug_and_display() {
        let s = Secret::new("S3cr3t!Pass".to_string()).unwrap();
        assert_eq!(format!("{s:?}"), SECRET_MASK);
        assert_eq!(format!("{s}"), SECRET_MASK);
        assert_eq!(s.expose(), "S3cr3t!Pass");
    }

    #[test]
    fn secret_rejects_short_values() {
        assert_eq!(
            Secret::new("abc".to_string()),
            Err(SecretError::TooShort { min: 4 })
        );
        assert!(Secret::new("abcd".to_string()).is_ok());
    }

    #[test]
    fn validates_names() {
        assert!(validate_secret_name("admin_pass").is_ok());
        assert!(validate_secret_name("_TOKEN_1").is_ok());
        assert!(validate_secret_name("").is_err());
        assert!(validate_secret_name("1bad").is_err());
        assert!(validate_secret_name("bad-name").is_err());
        assert!(validate_secret_name("bad.name").is_err());
    }

    #[test]
    fn formats_entry_key() {
        let ws = WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
        assert_eq!(
            secret_entry_key(&ws, DEFAULT_SECRET_ENV, "admin_pass"),
            "testlite/01ARZ3NDEKTSV4RRFFQ69G5FAV/default/admin_pass"
        );
    }
}
