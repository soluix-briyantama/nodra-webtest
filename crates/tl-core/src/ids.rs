//! Identifier types.
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdError {
    #[error("id must be 26 characters, got {0}")]
    Length(usize),
    #[error("id contains invalid character {0:?}")]
    Char(char),
    #[error("id first character must be 0-7")]
    Overflow,
}

/// ULID text form: 26 uppercase Crockford base32 chars, first char `0`-`7`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct WorkspaceId(String);

const ALPHABET: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn validate_ulid(s: &str) -> Result<(), IdError> {
    let n = s.chars().count();
    if n != 26 {
        return Err(IdError::Length(n));
    }
    if let Some(c) = s.chars().find(|c| !ALPHABET.contains(*c)) {
        return Err(IdError::Char(c));
    }
    if !matches!(s.as_bytes()[0], b'0'..=b'7') {
        return Err(IdError::Overflow);
    }
    Ok(())
}

impl WorkspaceId {
    pub fn parse(s: &str) -> Result<Self, IdError> {
        validate_ulid(s)?;
        Ok(Self(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WorkspaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for WorkspaceId {
    type Error = IdError;
    fn try_from(s: String) -> Result<Self, IdError> {
        Self::parse(&s)
    }
}

impl From<WorkspaceId> for String {
    fn from(id: WorkspaceId) -> String {
        id.0
    }
}

/// ULID text form of a test id; same rules as [`WorkspaceId`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct TestId(String);

impl TestId {
    pub fn parse(s: &str) -> Result<Self, IdError> {
        validate_ulid(s)?;
        Ok(Self(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for TestId {
    type Error = IdError;
    fn try_from(s: String) -> Result<Self, IdError> {
        Self::parse(&s)
    }
}

impl From<TestId> for String {
    fn from(id: TestId) -> String {
        id.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid() {
        assert!(WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZB").is_ok());
    }

    #[test]
    fn rejects_invalid() {
        assert!(WorkspaceId::parse("01jf3q8y2k7m5n9r4t6v8w0xzb").is_err());
        assert!(WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZ").is_err());
        assert!(WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZU").is_err());
        assert!(WorkspaceId::parse("81JF3Q8Y2K7M5N9R4T6V8W0XZB").is_err());
    }

    #[test]
    fn test_id_accepts_valid() {
        assert!(TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KM").is_ok());
    }

    #[test]
    fn test_id_rejects_invalid() {
        assert_eq!(
            TestId::parse("01jf3qa1b2c3d4e5f6g7h8j9km"),
            Err(IdError::Char('j'))
        );
        assert_eq!(
            TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9K"),
            Err(IdError::Length(25))
        );
        assert_eq!(
            TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KU"),
            Err(IdError::Char('U'))
        );
        assert_eq!(
            TestId::parse("81JF3QA1B2C3D4E5F6G7H8J9KM"),
            Err(IdError::Overflow)
        );
    }

    #[test]
    fn test_id_serde_round_trip() {
        let id = TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KM").unwrap();
        let j = serde_json::to_string(&id).unwrap();
        assert_eq!(j, "\"01JF3QA1B2C3D4E5F6G7H8J9KM\"");
        assert_eq!(serde_json::from_str::<TestId>(&j).unwrap(), id);
        assert!(serde_json::from_str::<TestId>("\"nope\"").is_err());
    }
}
