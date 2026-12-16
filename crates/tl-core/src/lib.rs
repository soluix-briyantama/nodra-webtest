//! Domain types and rules; no IO, no async.
#![forbid(unsafe_code)]

pub mod error;
pub mod ids;
pub mod ports;
pub mod schema;
pub mod time;
pub mod workspace;

pub use error::ErrorCode;
pub use ids::{IdError, WorkspaceId};
pub use ports::{Clock, DirEntryInfo, FileSystem};
pub use schema::{classify_schema, SchemaError, SchemaStatus, WORKSPACE_SCHEMA_VERSION};
pub use time::format_utc_millis;
pub use workspace::{Extra, Profile, Retention, Settings, Viewport, Workspace, WorkspaceHeader};
