-- Migration 4: Locator self-healing status, proposals, and locator health tracking (E12).
PRAGMA foreign_keys = OFF;

CREATE TABLE step_results_new (
  id INTEGER PRIMARY KEY,
  run_test_id TEXT NOT NULL REFERENCES run_tests(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL CHECK (seq >= 1),
  parent_seq INTEGER,
  test_path TEXT NOT NULL,
  step_id TEXT NOT NULL,
  action TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('passed','failed','errored','skipped','healed')),
  soft INTEGER NOT NULL DEFAULT 0 CHECK (soft IN (0, 1)),
  healed INTEGER NOT NULL DEFAULT 0 CHECK (healed IN (0, 1)),
  locator_json TEXT CHECK (locator_json IS NULL OR json_valid(locator_json)),
  value_masked TEXT,
  error_json TEXT CHECK (error_json IS NULL OR json_valid(error_json)),
  diagnostics_json TEXT CHECK (diagnostics_json IS NULL OR json_valid(diagnostics_json)),
  element_key TEXT,
  primary_locator_json TEXT CHECK (primary_locator_json IS NULL OR json_valid(primary_locator_json)),
  heal_candidates_json TEXT CHECK (heal_candidates_json IS NULL OR json_valid(heal_candidates_json)),
  started_at TEXT NOT NULL,
  duration_ms INTEGER NOT NULL,
  UNIQUE (run_test_id, seq)
) STRICT;

INSERT INTO step_results_new (
  id, run_test_id, seq, parent_seq, test_path, step_id, action, status,
  soft, healed, locator_json, value_masked, error_json, diagnostics_json,
  started_at, duration_ms
)
SELECT
  id, run_test_id, seq, parent_seq, test_path, step_id, action, status,
  soft, healed, locator_json, value_masked, error_json, diagnostics_json,
  started_at, duration_ms
FROM step_results;

DROP TABLE step_results;
ALTER TABLE step_results_new RENAME TO step_results;

CREATE TABLE locator_health (
  element_key TEXT PRIMARY KEY,
  total_runs INTEGER NOT NULL DEFAULT 0,
  passed_primary INTEGER NOT NULL DEFAULT 0,
  healed_count INTEGER NOT NULL DEFAULT 0,
  failed_count INTEGER NOT NULL DEFAULT 0,
  last_failure_at TEXT
) STRICT;

PRAGMA foreign_keys = ON;
