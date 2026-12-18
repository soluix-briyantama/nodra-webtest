//! History reads and delete: filtered keyset list, run detail with evidence, run delete.
use super::types::{
    HistoryCursor, HistoryFilter, HistoryPage, RunDetail, RunRow, RunTestDetail, RunTestRow,
};
use crate::StoreError;
use base64::prelude::{Engine, BASE64_STANDARD};
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use std::io::ErrorKind;
use tl_core::run::{Evidence, StepResult};
