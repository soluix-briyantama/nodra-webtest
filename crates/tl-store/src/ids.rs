use crate::StoreError;
use tl_core::WorkspaceId;

pub fn new_workspace_id() -> Result<WorkspaceId, StoreError> {
    WorkspaceId::parse(&ulid::Ulid::generate().to_string())
        .map_err(|e| StoreError::InvalidArgument(e.to_string()))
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
}
