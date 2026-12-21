use crate::StoreError;
use noj_core::{TestId, WorkspaceId};

pub fn new_workspace_id() -> Result<WorkspaceId, StoreError> {
    WorkspaceId::parse(&ulid::Ulid::generate().to_string())
        .map_err(|e| StoreError::InvalidArgument(e.to_string()))
}

pub fn new_test_id() -> Result<TestId, StoreError> {
    TestId::parse(&ulid::Ulid::generate().to_string())
        .map_err(|e| StoreError::InvalidArgument(e.to_string()))
}

pub fn new_run_id() -> Result<String, StoreError> {
    Ok(ulid::Ulid::generate().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_and_valid() {
        let (a, b) = (new_workspace_id().unwrap(), new_workspace_id().unwrap());
        assert_ne!(a, b);
        assert!(WorkspaceId::parse(a.as_str()).is_ok());
    }

    #[test]
    fn test_id_unique_and_valid() {
        let (a, b) = (new_test_id().unwrap(), new_test_id().unwrap());
        assert_ne!(a, b);
        assert!(TestId::parse(a.as_str()).is_ok());
    }
}
