//! Schema version gate for workspace files.

pub const WORKSPACE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaStatus {
    Supported,
    Newer { found: u32 },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SchemaError {
    #[error("schemaVersion must be a positive integer, got {0}")]
    Invalid(u32),
}

pub fn classify_schema(found: u32, supported: u32) -> Result<SchemaStatus, SchemaError> {
    match found {
        0 => Err(SchemaError::Invalid(found)),
        f if f > supported => Ok(SchemaStatus::Newer { found: f }),
        _ => Ok(SchemaStatus::Supported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies() {
        assert_eq!(classify_schema(1, 1), Ok(SchemaStatus::Supported));
        assert_eq!(classify_schema(3, 1), Ok(SchemaStatus::Newer { found: 3 }));
        assert_eq!(classify_schema(0, 1), Err(SchemaError::Invalid(0)));
    }
}
