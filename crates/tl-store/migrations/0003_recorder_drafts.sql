-- Recorder drafts stored in SQLite until explicitly saved as YAML tests (E05-S06).
-- Steps contain only secret placeholders ({{name}}), never plaintext secrets.
CREATE TABLE IF NOT EXISTS recorder_drafts (
    id TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    start_url TEXT NOT NULL,
    steps_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_recorder_drafts_created_at
    ON recorder_drafts (created_at DESC);
