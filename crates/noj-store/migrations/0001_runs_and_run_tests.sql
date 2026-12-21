CREATE TABLE runs (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('test','suite')),
  target TEXT NOT NULL,
  launched_from TEXT NOT NULL CHECK (launched_from IN ('gui','cli')),
  environment TEXT,
  profile TEXT,
  status TEXT NOT NULL CHECK (status IN ('running','passed','failed','errored','cancelled')),
  error TEXT,
  seed INTEGER,
  workers INTEGER NOT NULL DEFAULT 1 CHECK (workers >= 1),
  screenshots TEXT NOT NULL DEFAULT 'failures' CHECK (screenshots IN ('failures','all')),
  app_version TEXT NOT NULL,
  browser_name TEXT NOT NULL,
  browser_version TEXT NOT NULL,
  rerun_of TEXT REFERENCES runs(id) ON DELETE SET NULL,
  settings_json TEXT NOT NULL CHECK (json_valid(settings_json)),
  started_at TEXT NOT NULL,
  finished_at TEXT,
  CHECK ((status = 'running') = (finished_at IS NULL))
) STRICT;

CREATE INDEX idx_runs_started_at ON runs (started_at DESC, id DESC);
CREATE INDEX idx_runs_kind_target_started_at ON runs (kind, target, started_at DESC);
CREATE INDEX idx_runs_status_started_at ON runs (status, started_at DESC);

CREATE TABLE run_tests (
  id TEXT PRIMARY KEY,
  run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
  test_path TEXT NOT NULL,
  test_id TEXT NOT NULL,
  test_name TEXT NOT NULL,
  role TEXT NOT NULL DEFAULT 'test' CHECK (role IN ('test','setup','teardown')),
  data_row INTEGER NOT NULL DEFAULT 0 CHECK (data_row >= 0),
  data_label TEXT,
  attempt INTEGER NOT NULL DEFAULT 1 CHECK (attempt >= 1),
  status TEXT NOT NULL CHECK (status IN ('running','passed','failed','errored','skipped','cancelled')),
  flaky INTEGER NOT NULL DEFAULT 0 CHECK (flaky IN (0, 1)),
  error TEXT,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  duration_ms INTEGER,
  UNIQUE (run_id, role, test_path, data_row, attempt)
) STRICT;

CREATE INDEX idx_run_tests_run_id ON run_tests (run_id, test_path);
CREATE INDEX idx_run_tests_test_path_started_at ON run_tests (test_path, started_at DESC);
