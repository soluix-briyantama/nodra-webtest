CREATE TABLE step_results (
  id INTEGER PRIMARY KEY,
  run_test_id TEXT NOT NULL REFERENCES run_tests(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL CHECK (seq >= 1),
  parent_seq INTEGER,
  test_path TEXT NOT NULL,
  step_id TEXT NOT NULL,
  action TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('passed','failed','errored','skipped')),
  soft INTEGER NOT NULL DEFAULT 0 CHECK (soft IN (0, 1)),
  healed INTEGER NOT NULL DEFAULT 0 CHECK (healed IN (0, 1)),
  locator_json TEXT CHECK (locator_json IS NULL OR json_valid(locator_json)),
  value_masked TEXT,
  error_json TEXT CHECK (error_json IS NULL OR json_valid(error_json)),
  diagnostics_json TEXT CHECK (diagnostics_json IS NULL OR json_valid(diagnostics_json)),
  started_at TEXT NOT NULL,
  duration_ms INTEGER NOT NULL,
  UNIQUE (run_test_id, seq)
) STRICT;

CREATE TABLE artifacts (
  id TEXT PRIMARY KEY,
  run_test_id TEXT NOT NULL REFERENCES run_tests(id) ON DELETE CASCADE,
  step_result_id INTEGER REFERENCES step_results(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('screenshot','video','download')),
  rel_path TEXT NOT NULL UNIQUE,
  bytes INTEGER NOT NULL,
  created_at TEXT NOT NULL
) STRICT;

CREATE INDEX idx_artifacts_run_test_id ON artifacts (run_test_id);
CREATE INDEX idx_artifacts_step_result_id ON artifacts (step_result_id);
