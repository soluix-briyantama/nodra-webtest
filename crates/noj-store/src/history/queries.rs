//! History reads and delete: filtered keyset list, run detail with evidence, run delete.
use super::types::{
    ElementHealth, HealProposal, HistoryCursor, HistoryFilter, HistoryPage, RunDetail, RunRow,
    RunTestDetail, RunTestRow,
};
use crate::StoreError;
use base64::prelude::{Engine, BASE64_STANDARD};
use noj_core::run::{Evidence, StepResult};
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use std::io::ErrorKind;

use crate::session::OpenWorkspace;

const STATUSES: [&str; 5] = ["running", "passed", "failed", "errored", "cancelled"];
const ARTIFACT_DIR: &str = ".noj-test/artifacts";

const RUN_COLS: &str = "r.id, r.kind, r.target, \
    (SELECT t.test_name FROM run_tests t WHERE t.run_id = r.id ORDER BY t.started_at, t.attempt LIMIT 1), \
    r.launched_from, r.environment, r.profile, r.status, r.error, r.app_version, r.browser_name, \
    r.browser_version, r.started_at, r.finished_at, \
    CASE WHEN r.finished_at IS NULL THEN NULL ELSE CAST(round((unixepoch(r.finished_at, 'subsec') - unixepoch(r.started_at, 'subsec')) * 1000) AS INTEGER) END";

fn invalid(msg: impl Into<String>) -> StoreError {
    StoreError::InvalidArgument(msg.into())
}

fn db(e: rusqlite::Error) -> StoreError {
    StoreError::HistoryUnavailable {
        reason: format!("history query failed: {e}"),
    }
}

/// `^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$`
fn is_utc_millis(s: &str) -> bool {
    const PAT: &[u8] = b"dddd-dd-ddTdd:dd:dd.dddZ";
    s.len() == PAT.len()
        && s.bytes().zip(PAT).all(|(b, p)| match p {
            b'd' => b.is_ascii_digit(),
            _ => b == *p,
        })
}

/// Accepts `<26-char-ulid>-<seq>.png`, `<26-char-ulid>-video.mp4`, and `<26-char-ulid>-dl-<seq>.<ext>`.
/// Rejects path traversal (`/`, `\`, `..`).
pub(super) fn is_artifact_name(s: &str) -> bool {
    if s.contains('/') || s.contains('\\') || s.contains("..") {
        return false;
    }
    let Some((id, rest)) = s.split_once('-') else {
        return false;
    };
    let valid_id = id.len() == 26
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    if !valid_id {
        return false;
    }
    if rest == "video.mp4" {
        return true;
    }
    // `<run>-<test>-<attempt>-video.mp4`
    if let Some((test_id, attempt)) = rest
        .strip_suffix("-video.mp4")
        .and_then(|m| m.split_once('-'))
    {
        return test_id.len() == 26
            && test_id.bytes().all(|b| b.is_ascii_alphanumeric())
            && !attempt.is_empty()
            && attempt.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(seq) = rest.strip_suffix(".png") {
        return !seq.is_empty() && seq.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(dl_rest) = rest.strip_prefix("dl-") {
        if let Some((seq, ext)) = dl_rest.split_once('.') {
            return !seq.is_empty()
                && seq.bytes().all(|b| b.is_ascii_digit())
                && !ext.is_empty()
                && ext.len() <= 16
                && ext.bytes().all(|b| b.is_ascii_alphanumeric());
        }
    }
    false
}

fn present(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

fn run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RunRow> {
    Ok(RunRow {
        id: r.get(0)?,
        kind: r.get(1)?,
        target: r.get(2)?,
        title: r.get(3)?,
        launched_from: r.get(4)?,
        environment: r.get(5)?,
        profile: r.get(6)?,
        status: r.get(7)?,
        error: r.get(8)?,
        app_version: r.get(9)?,
        browser_name: r.get(10)?,
        browser_version: r.get(11)?,
        started_at: r.get(12)?,
        finished_at: r.get(13)?,
        duration_ms: r.get(14)?,
    })
}

fn corrupt(what: &str, e: impl std::fmt::Display) -> StoreError {
    StoreError::HistoryUnavailable {
        reason: format!("stored {what} is unreadable: {e}"),
    }
}

fn json<T: serde::de::DeserializeOwned>(
    what: &str,
    s: Option<String>,
) -> Result<Option<T>, StoreError> {
    s.map(|s| serde_json::from_str(&s).map_err(|e| corrupt(what, e)))
        .transpose()
}

impl OpenWorkspace {
    /// Newest first. `limit` is clamped to 1..=200.
    pub fn list_history(
        &self,
        filter: &HistoryFilter,
        cursor: Option<&HistoryCursor>,
        limit: u32,
    ) -> Result<HistoryPage, StoreError> {
        let store = self.history_store()?;
        let limit = limit.clamp(1, 200);
        let mut conds: Vec<&str> = Vec::new();
        let mut args: Vec<Value> = Vec::new();
        let mut add = |cond: &'static str, v: &str| {
            conds.push(cond);
            args.push(Value::Text(v.to_owned()));
        };
        if let Some(t) = present(&filter.test) {
            add(
                "r.id IN (SELECT run_id FROM run_tests WHERE test_path = ?)",
                t,
            );
        }
        if let Some(s) = present(&filter.suite) {
            add("(r.kind = 'suite' AND r.target = ?)", s);
        }
        if let Some(s) = present(&filter.status) {
            if !STATUSES.contains(&s) {
                return Err(invalid(format!("invalid status: {s}")));
            }
            add("r.status = ?", s);
        }
        if let Some(e) = present(&filter.environment) {
            add("r.environment = ?", e);
        }
        for (v, cond, name) in [
            (&filter.from, "r.started_at >= ?", "from"),
            (&filter.to, "r.started_at <= ?", "to"),
        ] {
            if let Some(d) = present(v) {
                if !is_utc_millis(d) {
                    return Err(invalid(format!("invalid {name} date: {d}")));
                }
                add(cond, d);
            }
        }
        if let Some(c) = cursor {
            conds.push("(r.started_at, r.id) < (?, ?)");
            args.push(Value::Text(c.started_at.clone()));
            args.push(Value::Text(c.id.clone()));
        }
        let wh = if conds.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conds.join(" AND "))
        };
        args.push(Value::Integer(i64::from(limit) + 1));
        let sql = format!(
            "SELECT {RUN_COLS} FROM runs r {wh} ORDER BY r.started_at DESC, r.id DESC LIMIT ?"
        );
        let conn = store.reader()?;
        let mut stmt = conn.prepare(&sql).map_err(db)?;
        let mut runs = stmt
            .query_map(params_from_iter(args), run_row)
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        let next = if runs.len() > limit as usize {
            runs.truncate(limit as usize);
            runs.last().map(|r| HistoryCursor {
                started_at: r.started_at.clone(),
                id: r.id.clone(),
            })
        } else {
            None
        };
        Ok(HistoryPage { runs, next })
    }

    pub fn get_run(&self, run_id: &str) -> Result<RunDetail, StoreError> {
        let conn = self.history_store()?.reader()?;
        let run = conn
            .query_row(
                &format!("SELECT {RUN_COLS} FROM runs r WHERE r.id = ?"),
                [run_id],
                run_row,
            )
            .optional()
            .map_err(db)?
            .ok_or_else(|| invalid(format!("run not found: {run_id}")))?;
        let mut stmt = conn
            .prepare(
                "SELECT id, test_path, test_id, test_name, data_row, data_label, attempt, status, error, started_at, \
                 finished_at, duration_ms FROM run_tests WHERE run_id = ? ORDER BY started_at, data_row, attempt",
            )
            .map_err(db)?;
        let rows = stmt
            .query_map([run_id], |r| {
                Ok(RunTestRow {
                    id: r.get(0)?,
                    test_path: r.get(1)?,
                    test_id: r.get(2)?,
                    test_name: r.get(3)?,
                    data_row: r.get(4)?,
                    data_label: r.get(5)?,
                    attempt: r.get(6)?,
                    status: r.get(7)?,
                    error: r.get(8)?,
                    started_at: r.get(9)?,
                    finished_at: r.get(10)?,
                    duration_ms: r.get(11)?,
                })
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        let mut tests = Vec::with_capacity(rows.len());
        for row in rows {
            let steps = self.load_steps(&conn, &row)?;
            tests.push(RunTestDetail { row, steps });
        }
        let video_rel_path: Option<String> = conn
            .query_row(
                "SELECT a.rel_path FROM artifacts a \
                 JOIN run_tests t ON t.id = a.run_test_id \
                 WHERE t.run_id = ? AND a.kind = 'video' LIMIT 1",
                [run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        Ok(RunDetail {
            run,
            tests,
            video_rel_path,
        })
    }

    fn load_steps(&self, conn: &Connection, t: &RunTestRow) -> Result<Vec<StepResult>, StoreError> {
        let mut stmt = conn
            .prepare(
                "SELECT s.seq, s.parent_seq, s.test_path, s.step_id, s.action, s.status, s.soft, \
                 s.locator_json, s.error_json, s.diagnostics_json, s.started_at, s.duration_ms, \
                 (SELECT a.rel_path FROM artifacts a WHERE a.step_result_id = s.id AND a.kind = 'screenshot' LIMIT 1), \
                 s.primary_locator_json, s.element_key, s.heal_candidates_json \
                 FROM step_results s WHERE s.run_test_id = ? ORDER BY s.seq",
            )
            .map_err(db)?;
        let raw = stmt
            .query_map([&t.id], |r| {
                Ok((
                    r.get::<_, u32>(0)?,
                    r.get::<_, Option<u32>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, bool>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, u32>(11)?,
                    r.get::<_, Option<String>>(12)?,
                    r.get::<_, Option<String>>(13)?,
                    r.get::<_, Option<String>>(14)?,
                    r.get::<_, Option<String>>(15)?,
                ))
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        let mut steps = Vec::with_capacity(raw.len());
        for (
            seq,
            parent_seq,
            test_path,
            step_id,
            action,
            status,
            soft,
            loc,
            err,
            diag,
            started_at,
            duration_ms,
            art,
            primary_loc,
            element_key,
            heal_cands,
        ) in raw
        {
            let mut evidence: Option<Evidence> = json("diagnostics", diag)?;
            if let Some(rel) = art {
                let png = self.read_artifact(&rel);
                let ev = evidence.get_or_insert_with(Evidence::default);
                match png {
                    Some(b) => ev.screenshot_png_base64 = Some(BASE64_STANDARD.encode(b)),
                    None => {
                        if !ev.omitted.iter().any(|o| o == "screenshot") {
                            ev.omitted.push("screenshot".into());
                        }
                    }
                }
            }
            steps.push(StepResult {
                seq,
                parent_seq,
                test_path,
                step_id,
                action: serde_json::from_value(serde_json::Value::String(action))
                    .map_err(|e| corrupt("action", e))?,
                status: serde_json::from_value(serde_json::Value::String(status))
                    .map_err(|e| corrupt("status", e))?,
                soft,
                locator: json("locator", loc)?,
                error: json("error", err)?,
                evidence,
                started_at,
                duration_ms,
                attempt: t.attempt,
                primary_locator: json("primary_locator", primary_loc)?,
                element_key,
                heal_candidates: json("heal_candidates", heal_cands)?.unwrap_or_default(),
            });
        }
        Ok(steps)
    }

    /// Lists post-run healing proposals (healed fallbacks and failed-step similarity candidates) for `run_id`.
    pub fn list_heal_proposals(&self, run_id: &str) -> Result<Vec<HealProposal>, StoreError> {
        let store = self.history_store()?;
        let conn = store.reader()?;
        let mut stmt = conn
            .prepare(
                "SELECT s.step_id, s.test_path, s.element_key, s.status, \
                        s.primary_locator_json, s.locator_json, s.heal_candidates_json \
                 FROM step_results s \
                 JOIN run_tests t ON t.id = s.run_test_id \
                 WHERE t.run_id = ?1 AND (s.status = 'healed' OR s.heal_candidates_json IS NOT NULL) \
                 ORDER BY t.attempt DESC, s.seq ASC",
            )
            .map_err(db)?;
        let rows = stmt
            .query_map([run_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        let mut out = Vec::with_capacity(rows.len());
        for (step_id, test_path, element_key, status, primary_json, loc_json, cands_json) in rows {
            let resolved: Option<noj_core::run::ResolvedLocator> = json("locator", loc_json)?;
            out.push(HealProposal {
                run_id: run_id.to_owned(),
                step_id,
                test_path,
                element_key,
                status,
                primary_locator: json("primary_locator", primary_json)?,
                fallback_locator: resolved.map(|r| r.locator),
                candidates: json("heal_candidates", cands_json)?.unwrap_or_default(),
            });
        }
        Ok(out)
    }

    /// Lists elements ordered by instability rate `(failed + healed) / total_runs` descending (E12-S03).
    pub fn list_unstable_elements(&self, limit: u32) -> Result<Vec<ElementHealth>, StoreError> {
        let store = self.history_store()?;
        let conn = store.reader()?;
        let limit = limit.clamp(1, 200);
        let mut stmt = conn
            .prepare(
                "SELECT element_key, total_runs, passed_primary, healed_count, failed_count, last_failure_at \
                 FROM locator_health \
                 WHERE total_runs > 0 \
                 ORDER BY CAST(failed_count + healed_count AS REAL) / CAST(total_runs AS REAL) DESC, \
                          failed_count DESC, element_key ASC \
                 LIMIT ?1",
            )
            .map_err(db)?;
        let rows = stmt
            .query_map([limit], |r| {
                let total: i64 = r.get(1)?;
                let passed: i64 = r.get(2)?;
                let healed: i64 = r.get(3)?;
                let failed: i64 = r.get(4)?;
                let rate = if total > 0 {
                    (failed + healed) as f64 / total as f64
                } else {
                    0.0
                };
                Ok(ElementHealth {
                    element_key: r.get(0)?,
                    total_runs: total.max(0) as u64,
                    passed_primary: passed.max(0) as u64,
                    healed_count: healed.max(0) as u64,
                    failed_count: failed.max(0) as u64,
                    instability_rate: rate,
                    last_failure_at: r.get(5)?,
                })
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        Ok(rows)
    }

    /// `None` for a hostile name or an unreadable file.
    fn read_artifact(&self, rel: &str) -> Option<Vec<u8>> {
        if !is_artifact_name(rel) {
            return None;
        }
        let p = self
            .workspace_root()
            .resolve(&format!("{ARTIFACT_DIR}/{rel}"))
            .ok()?;
        let size = self.deps().fs.len(p.abs()).ok()?;
        if size > super::recorder::MAX_SCREENSHOT_BYTES as u64 {
            return None;
        }
        let bytes = self.deps().fs.read(p.abs()).ok()?;
        (bytes.len() <= super::recorder::MAX_SCREENSHOT_BYTES).then_some(bytes)
    }

    /// Refuses a running run. Row and cascade go in one transaction, files after the commit.
    pub fn delete_run(&self, run_id: &str) -> Result<(), StoreError> {
        let store = self.history_store()?;
        let id = run_id.to_owned();
        let paths = store.with_writer(move |conn| {
            let tx = conn.transaction()?;
            let status: Option<String> = tx
                .query_row("SELECT status FROM runs WHERE id = ?", [&id], |r| r.get(0))
                .optional()?;
            let out = match status.as_deref() {
                None => Err(format!("run not found: {id}")),
                Some("running") => Err("run is still running".to_owned()),
                Some(_) => {
                    let paths = tx
                        .prepare(
                            "SELECT a.rel_path FROM artifacts a JOIN run_tests t ON t.id = a.run_test_id WHERE t.run_id = ?",
                        )?
                        .query_map(params![id], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    tx.execute("DELETE FROM runs WHERE id = ?", [&id])?;
                    Ok(paths)
                }
            };
            if out.is_ok() {
                tx.commit()?;
            }
            Ok(out)
        })?;
        let paths = paths.map_err(invalid)?;
        self.remove_downloads(&[run_id.to_owned()]);
        // Every file is tried; the first failure is returned after the loop (the row is already gone).
        let mut first_err = None;
        for rel in paths {
            // Videos are stored with the directory prefix.
            let rel = rel
                .strip_prefix(ARTIFACT_DIR)
                .and_then(|r| r.strip_prefix('/'))
                .unwrap_or(&rel);
            if !is_artifact_name(rel) {
                continue; // never touch a path that is not a flat artifact name
            }
            let p = self
                .workspace_root()
                .resolve(&format!("{ARTIFACT_DIR}/{rel}"))?;
            match self.deps().fs.remove_file(p.abs()) {
                Err(e) if e.kind() != ErrorKind::NotFound && first_err.is_none() => {
                    first_err = Some(StoreError::io(p.abs(), e));
                }
                _ => {}
            }
        }
        first_err.map_or(Ok(()), Err)
    }
}
