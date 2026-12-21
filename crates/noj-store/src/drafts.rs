//! Recorder draft persistence in SQLite (`recorder_drafts`, E05-S06).
use rusqlite::{params, Connection, OptionalExtension};
use noj_core::testcase::Step;

use crate::error::StoreError;

#[derive(Debug, Clone, PartialEq)]
pub struct RecorderDraft {
    pub id: String,
    pub created_at: String,
    pub start_url: String,
    pub steps: Vec<Step>,
}

pub fn save_draft(conn: &Connection, draft: &RecorderDraft) -> Result<(), StoreError> {
    let steps_json = serde_json::to_string(&draft.steps)
        .map_err(|e| StoreError::InvalidArgument(format!("serialize draft steps: {e}")))?;
    conn.execute(
        "INSERT OR REPLACE INTO recorder_drafts (id, created_at, start_url, steps_json)
         VALUES (?1, ?2, ?3, ?4)",
        params![draft.id, draft.created_at, draft.start_url, steps_json],
    )
    .map_err(|e| StoreError::HistoryUnavailable {
        reason: e.to_string(),
    })?;
    Ok(())
}

pub fn list_drafts(conn: &Connection) -> Result<Vec<RecorderDraft>, StoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, created_at, start_url, steps_json
             FROM recorder_drafts
             ORDER BY created_at DESC",
        )
        .map_err(|e| StoreError::HistoryUnavailable {
            reason: e.to_string(),
        })?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| StoreError::HistoryUnavailable {
            reason: e.to_string(),
        })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, created_at, start_url, steps_json) =
            row.map_err(|e| StoreError::HistoryUnavailable {
                reason: e.to_string(),
            })?;
        let steps: Vec<Step> = serde_json::from_str(&steps_json).unwrap_or_default();
        out.push(RecorderDraft {
            id,
            created_at,
            start_url,
            steps,
        });
    }
    Ok(out)
}

pub fn get_draft(conn: &Connection, id: &str) -> Result<Option<RecorderDraft>, StoreError> {
    let row = conn
        .query_row(
            "SELECT id, created_at, start_url, steps_json
             FROM recorder_drafts
             WHERE id = ?1",
            params![id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|e| StoreError::HistoryUnavailable {
            reason: e.to_string(),
        })?;
    Ok(
        row.map(|(id, created_at, start_url, steps_json)| RecorderDraft {
            id,
            created_at,
            start_url,
            steps: serde_json::from_str(&steps_json).unwrap_or_default(),
        }),
    )
}

pub fn delete_draft(conn: &Connection, id: &str) -> Result<(), StoreError> {
    conn.execute("DELETE FROM recorder_drafts WHERE id = ?1", params![id])
        .map_err(|e| StoreError::HistoryUnavailable {
            reason: e.to_string(),
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::migrations::{apply, MIGRATIONS};
    use noj_core::testcase::ActionKind;

    #[test]
    fn roundtrips_recorder_drafts_in_sqlite() {
        let mut conn = Connection::open_in_memory().unwrap();
        let v = apply(&mut conn, MIGRATIONS).unwrap();
        assert!(v >= 3);

        let draft = RecorderDraft {
            id: "draft_1".into(),
            created_at: "2026-12-20T08:00:00.000Z".into(),
            start_url: "https://tujupan.vercel.app/admin/login".into(),
            steps: vec![Step {
                id: "s1".into(),
                action: ActionKind::Navigate,
                target: None,
                value: Some("https://tujupan.vercel.app/admin/login".into()),
                options: None,
                enabled: true,
                extra: Default::default(),
            }],
        };
        save_draft(&conn, &draft).unwrap();
        assert_eq!(list_drafts(&conn).unwrap().len(), 1);
        assert_eq!(get_draft(&conn, "draft_1").unwrap(), Some(draft));
        delete_draft(&conn, "draft_1").unwrap();
        assert!(list_drafts(&conn).unwrap().is_empty());
    }
}
