//! Run history retention pruning and orphan artifact sweep (E07-S06).
use std::collections::HashSet;
use std::io::ErrorKind;

use crate::error::StoreError;
use crate::history::queries::is_artifact_name;
use crate::session::OpenWorkspace;

pub const DEFAULT_KEEP_RUNS: u32 = 50;
const ARTIFACTS_DIR: &str = ".noj-test/artifacts";

/// Screenshots are stored as bare file names, videos as workspace-relative paths.
fn workspace_rel(rel: String) -> String {
    if rel.contains('/') {
        rel
    } else {
        format!("{ARTIFACTS_DIR}/{rel}")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub runs_deleted: usize,
    pub files_deleted: usize,
}

impl OpenWorkspace {
    /// Deletes finished runs beyond `keep_runs` (newest kept), removes their artifact files,
    /// sweeps unreferenced orphan files in `.noj-test/artifacts/`, and truncates the SQLite WAL.
    pub fn prune_runs(&self, keep_runs: u32) -> Result<PruneReport, StoreError> {
        let Some(store) = self.history() else {
            return Ok(PruneReport::default());
        };
        let writer = store.writer()?;
        let keep = i64::from(keep_runs);

        let (old_ids, deleted_rels, referenced_rels) = writer.with_writer(move |conn| {
            let tx = conn.transaction()?;
            let mut stmt = tx.prepare(
                "SELECT id FROM runs WHERE status != 'running' \
                 ORDER BY started_at DESC, id DESC LIMIT -1 OFFSET ?1",
            )?;
            let old_ids: Vec<String> = stmt
                .query_map([keep], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);

            let mut deleted_rels = Vec::new();
            for run_id in &old_ids {
                let mut astmt = tx.prepare(
                    "SELECT a.rel_path FROM artifacts a \
                     JOIN run_tests t ON t.id = a.run_test_id \
                     WHERE t.run_id = ?1",
                )?;
                let rels: Vec<String> = astmt
                    .query_map([run_id], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                deleted_rels.extend(rels.into_iter().map(workspace_rel));
                drop(astmt);
                tx.execute("DELETE FROM runs WHERE id = ?1", [run_id])?;
            }

            let mut rstmt = tx.prepare("SELECT rel_path FROM artifacts")?;
            let referenced: HashSet<String> = rstmt
                .query_map([], |r| r.get(0).map(workspace_rel))?
                .collect::<rusqlite::Result<HashSet<_>>>()?;
            drop(rstmt);

            tx.commit()?;
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            Ok((old_ids, deleted_rels, referenced))
        })?;
        let runs_deleted = old_ids.len();

        let fs = &*self.deps().fs;
        let mut files_deleted = 0usize;
        let mut removed = HashSet::new();

        for rel in deleted_rels {
            if !removed.insert(rel.clone()) {
                continue;
            }
            if let Ok(wp) = self.workspace_root().resolve(&rel) {
                match fs.remove_file(wp.abs()) {
                    Ok(()) => files_deleted += 1,
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(_) => {}
                }
            }
        }

        // Sweep orphan artifact files in `.noj-test/artifacts/`.
        if let Ok(dir_wp) = self.workspace_root().resolve(ARTIFACTS_DIR) {
            if fs.is_dir(dir_wp.abs()) {
                if let Ok(entries) = fs.read_dir(dir_wp.abs()) {
                    for entry in entries {
                        if entry.is_dir || !is_artifact_name(&entry.name) {
                            continue;
                        }
                        let rel = format!("{ARTIFACTS_DIR}/{}", entry.name);
                        if !referenced_rels.contains(&rel) && !removed.contains(&rel) {
                            if let Ok(wp) = self.workspace_root().resolve(&rel) {
                                if fs.remove_file(wp.abs()).is_ok() {
                                    files_deleted += 1;
                                }
                            }
                        }
                    }
                }
            }
        }

        self.remove_downloads(&old_ids);

        Ok(PruneReport {
            runs_deleted,
            files_deleted,
        })
    }

    /// Best effort: removes the `{run_id}-{test_id}` download folders of deleted runs.
    pub(crate) fn remove_downloads(&self, run_ids: &[String]) {
        let fs = &*self.deps().fs;
        let Ok(dir) = self.workspace_root().resolve(".noj-test/downloads") else {
            return;
        };
        for entry in fs.read_dir(dir.abs()).unwrap_or_default() {
            let owned = |id: &String| {
                let rest = entry.name.strip_prefix(id.as_str());
                rest.is_some_and(|r| r.starts_with('-'))
            };
            if entry.is_dir && run_ids.iter().any(owned) {
                let _ = fs.remove_dir_all(&dir.abs().join(&entry.name));
            }
        }
    }
}
