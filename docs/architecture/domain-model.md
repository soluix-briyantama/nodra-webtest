# Domain Model

Entities, invariants, file shapes, and SQLite tables of noj-test. Types live in `noj-core` (no IO); file reading and writing and SQLite live in `noj-store`. Requirement text: [requirements](../product/requirements.md). Persistence rules (pragmas, migrations, atomic write, retention): [database standards](../engineering/database-standards.md). Layering: [clean architecture](clean-architecture.md). Names and values marked *(proposal)* are fixed by the owning epic's design (D11).

```mermaid
classDiagram
  class Workspace { id; schemaVersion; settings }
  class Profile { browser; headless; viewport; permissions }
  class Environment { name; variables; secrets }
  class Test { id; name; tags; params; timeoutMs; retries }
  class Step { id; action; target; value; options; enabled }
  class Target
  class Element { ref; locators }
  class Locator { kind }
  class Suite { name; tests or tagExpression }
  class Run { id; status; seed }
  class RunTest { testPath; dataRow; attempt; status }
  class StepResult { seq; status; healed; soft }
  class WidgetAdapter { id; ops }

  Workspace "1" o-- "*" Test
  Workspace "1" o-- "*" Element
  Workspace "1" o-- "*" Suite
  Workspace "1" o-- "*" Environment
  Workspace "1" o-- "*" Profile
  Test "1" o-- "*" Step
  Step "1" --> "1" Target
  Target "1" --> "0..1" Element : by ref
  Target "1" o-- "*" Locator : inline
  Element "1" o-- "1..*" Locator
  Suite "1" --> "*" Test
  Run "1" o-- "*" RunTest
  RunTest "1" o-- "*" StepResult
  Run "*" --> "0..1" Suite
  Run "*" --> "0..1" Environment
  Run "*" --> "0..1" Profile
  StepResult "*" --> "1" Step : step id
  Step "*" ..> "0..1" WidgetAdapter : adapter
```

## Entities

| Entity | Stored in | Description | Req |
|---|---|---|---|
| Workspace | `noj-test.workspace.yml` | Root folder with marker file, stable `id`, `schemaVersion`, settings (locator order, test id attribute, default timeout, retention), workspace variables, and profiles | R1, R4.4, R9.4 |
| Test | `tests/**/*.yml` | Name, description, tags, per-test timeout and retry count, parameters, ordered steps; may call other tests | R2.6, R2.7 |
| Step | inside a Test | One declarative action: `action`, `target`, `value`, `options`; enabled flag; short stable `id` unique within the test | R2.1-R2.3, D4 |
| Target | inside a Step | Either an element reference or an inline locator list; absent for actions without a target (navigate, press key to page) | R4.2 |
| Element | `elements/*.yml` | Named entry with an ordered locator list; `ref` is `<file-stem>.<name>` | R4.1, D5 |
| Locator | inside Element or Target | One way to find an element: `testid`, `role`, `label`, `text`, `placeholder`, `css`, `xpath`, `near` | R4.3 |
| Suite | `suites/*.yml` | Ordered test list or tag expression, setup and teardown tests, shared environment, profile, retry, mode | R10.1, R10.2, R10.4 |
| Environment | `environments/*.yml` | Named variable set (dev, staging, prod), secret names without values, optional login rate limit | R7.3, R7.5, R18.8 |
| Profile | `profiles` map in the workspace file | Browser launch settings: browser, headless, viewport, emulation, locale, timezone, geolocation, permissions, flags, proxy, persistent data dir (opt-in) | R6.2, R6.3 |
| Run | SQLite `runs` | One execution of a test or suite with its effective settings, browser and app versions, seed | R9.1, R9.6 |
| RunTest | SQLite `run_tests` | One test attempt inside a run; one row per data row and per attempt | R7.4, R5.5, R9.7 |
| StepResult | SQLite `step_results` | Status, duration, resolved locator, error, diagnostics of one executed step | R5.1, R5.3 |
| WidgetAdapter | code in `noj-engine` | Engine and recorder logic for one component library; no persistence | R18.3-R18.5, NFR-10 |

Data files (`data/*.csv`, `data/*.json`, R7.4) are plain inputs, not entities: rows are read at run time and never copied into SQLite beyond `run_tests.data_row` and `data_label`.

## Invariants

- **D3:** workspace files are the source of truth. The database holds run history, step results, artifact index, recorder drafts, and locator health only. Deleting it never loses a test, element, suite, environment, or data file (NFR-5).
- **D4:** a test is data. Every behavior of a step is expressed by `action`, `target`, `value`, `options`; the only code-bearing action is `script` (R14, Fase 4).
- **D5:** an Element has at least one Locator. Locators are tried in list order; the list is stored in ranked order (R4.4). A fallback that succeeds never rewrites the file; only a user confirmation does (R16.2).
- **D7:** `noj-core` types and `noj-engine` semantics are shared by GUI and CLI; no entity has a GUI-only or CLI-only field.
- **D10:** auto-wait is the default. `options.timeoutMs` overrides it; a fixed-time wait is a `waitFor` with `kind: time` and is flagged in the editor (R8.4).
- Workspace identity: `id` is a ULID written once at creation and kept when the folder is moved or cloned. It namespaces OS credential store entries (R7.5).
- Test identity: `id` is a ULID in the test file and survives rename and move; `run_tests.test_id` follows it so history follows renames. The path is the call key between tests (see below).
- Test calls form a directed acyclic graph. A `runTest` step that would close a cycle is rejected at save time, with the path listed (R2.7).
- Element refs are unique by construction: file stems are unique within `elements/` (flat folder, no subfolders) and element names within a file do not contain `.`.
- A Step references an Element that exists; a dangling ref is a validation error in the editor and a failure before acting at run time (R2.5, R7.7).
- A Suite defines `tests` or `tagExpression`, never both.
- Secret values never appear in workspace files, SQLite, artifacts, logs, or reports. Files hold secret names; SQLite holds masked strings (R1.6, R7.5, R9.6, R18.13).
- Serialization is deterministic: re-saving an unchanged entity is byte-identical (R1.3).
- Every file carries `schemaVersion`. A newer version than the app supports opens read-only (R1.4).
- Results are append-only. A StepResult is never updated after the RunTest finishes. A run is never left `running`: on start the engine marks stale `running` runs `errored` with reason `interrupted` (R5.7).
- Steps in one test run strictly in order; parallelism exists only between RunTests (R5.6, R10.3).
- Variable resolution is a pure function of the scopes in this order, highest first: stored-in-run values, data row, test parameters, active environment, workspace variables (R7.2).
- A healed step (`step_results.healed = 1`) has status `passed`; promotion to the file happens only through a user-accepted `heal_proposals` row (R16.1, R16.2).

## File Layout and Shapes

```text
my-workspace/
  noj-test.workspace.yml
  tests/            login/valid-login.yml, checkout.yml
  elements/         login.yml
  suites/           regression.yml
  environments/     dev.yml, staging.yml
  data/             users.csv
  .noj-test/        noj-test.db, artifacts/, .gitignore   (git-ignored, R9.4)
```

Rules shared by all shapes (full list in [database standards](../engineering/database-standards.md#6-workspace-file-standards)): YAML, UTF-8, LF, 2-space indent, `schemaVersion: 1` first, key order fixed by the schema (not alphabetical) in the order shown below, maps of user-named keys sorted alphabetically, lists keep the user's order. Optional fields with default values are omitted *(proposal)*.

### Workspace: `noj-test.workspace.yml`

| Key order | Key | Notes |
|---|---|---|
| 1 | `schemaVersion` | integer |
| 2 | `id` | ULID |
| 3 | `name` | display name |
| 4 | `settings` | `testIdAttribute` (default `data-testid`), `locatorOrder`, `timeoutMs` (default 10000 *(proposal)*), `retention`, `defaultEnvironment`, `defaultProfile` |
| 5 | `variables` | non-secret workspace variables |
| 6 | `profiles` | map of name to Profile |

```yaml
schemaVersion: 1
id: 01JF3Q8Y2K7M5N9R4T6V8W0XZB
name: BCAF regression
settings:
  testIdAttribute: data-testid
  locatorOrder:
  - testid
  - role
  - label
  - text
  - placeholder
  - css
  - xpath
  timeoutMs: 10000
  retention:
    keepRuns: 50
  defaultEnvironment: dev
  defaultProfile: chrome-headed
variables:
  appName: Sales Incentive
profiles:
  chrome-headed:
    browser: chrome
    headless: false
    viewport:
      width: 1366
      height: 768
    locale: en-US
    timezone: Asia/Jakarta
    permissions:
      camera: deny
      microphone: deny
      notifications: deny
  edge-headless:
    browser: edge
    headless: true
    viewport:
      width: 1920
      height: 1080
```

The example is the canonical emitted form (block style, lists not indented under their key); flow style such as `[a, b]` is read and normalized on the next save ([ADR-0010](adr/0010-yaml-crate.md)).

Profile keys: `browser` (`chrome`, `edge`; `firefox`, `safari` with the WebDriver adapter, R6.5), `headless`, `viewport`, `device`, `locale`, `timezone`, `geolocation` (`latitude`, `longitude`), `permissions` (camera, microphone, notifications, clipboard: `allow` or `deny`), `flags` (list), `proxy`, `userDataDir`. An absent `userDataDir` means a dedicated temporary directory per run (R6.2); a value is a persistent profile and is flagged non-portable.

Validation (`noj_core::validate_profile`, pure; errors block saving and launching, warnings are shown):

| Key | Rule | Severity |
|---|---|---|
| name | 1-64 characters: letters, digits, space, dot, dash, underscore | error |
| `browser` | `chrome` or `edge` | error |
| `viewport` | width and height 100-10000 | error |
| `device` | one of the device table | error |
| `device` + `viewport` | both set: the device wins | warning |
| `locale` | looks like `en-US` | error |
| `timezone` | shape only (`Asia/Jakarta`); the browser rejects an unknown zone | error |
| `geolocation` | latitude -90..90, longitude -180..180, finite | error |
| `permissions` | key in the permission list, value `allow` or `deny` | error |
| `flags[i]` | starts with `--`, one argument | error |
| `flags[i]` | `--remote-debugging-port/-address/-pipe`, `--remote-allow-origins` (debug port exposure); `--user-data-dir`, `--headless`, `--proxy-server` (set by noj-test) | error |
| `flags[i]` | `--disable-web-security`, `--load-extension`, `--disable-extensions-except`, `--no-sandbox`, `--ignore-certificate-errors`, `--allow-running-insecure-content`, `--disable-site-isolation-trials` | warning |
| `proxy` | `http`, `https`, `socks4` or `socks5` URL with host and optional port, no credentials | error |
| `userDataDir` | absolute path without `..` | error |
| `userDataDir` | valid value: persistent, non-portable, may hold secrets | warning |

Device presets (all mobile, touch on; the user agent is not overridden):

| Device | Width | Height | Scale |
|---|---|---|---|
| iPhone 14 | 390 | 844 | 3 |
| Pixel 7 | 412 | 915 | 2.625 |
| iPad Air | 820 | 1180 | 2 |
| Galaxy S20 | 360 | 800 | 3 |

Permissions: `camera`, `microphone`, `notifications`, `clipboard` (read and write), each `allow` or `deny`; an absent key keeps the browser default.

Persistent profile directories: noj-test writes a `.noj-test-profile` marker file into the directory and later accepts only a missing, empty or marked directory. It never uses a browser's own default user data directory (for example Chrome's `User Data`).

### Test: `tests/**/*.yml`

Key order: `schemaVersion`, `id`, `name`, `description`, `tags`, `timeoutMs`, `retries`, `params`, `steps`. Step key order: `id`, `action`, `target`, `value`, `options`, `enabled`.

```yaml
schemaVersion: 1
id: 01JF3QA1B2C3D4E5F6G7H8J9KM
name: Valid login
description: Sales Incentive login reaches the dashboard.
tags:
- smoke
- login
timeoutMs: 15000
retries: 1
params:
- name: username
  default: "{{username}}"
steps:
- id: s1
  action: navigate
  value: "{{baseUrl}}/login"
- id: s2
  action: type
  target:
    element: login.username
  value: "{{username}}"
- id: s3
  action: type
  target:
    element: login.password
  value: "{{password}}"
- id: s4
  action: click
  target:
    locators:
    - kind: role
      name: Login
      role: button
    - kind: css
      value: form button[type=submit]
  options:
    timeoutMs: 20000
- id: s5
  action: assert
  target:
    element: dashboard.heading
  value: Dashboard
  options:
    check: textContains
- id: s6
  action: widget
  target:
    element: dashboard.grid
  options:
    adapter: ag-grid
    column: Name
    op: findRow
    text: Budi
- id: s7
  action: runTest
  value: shared/logout
  options:
    args:
      reason: end-of-test
  enabled: false
```

Action names: `navigate`, `click`, `doubleClick`, `rightClick`, `hover`, `type`, `clear`, `selectOption`, `check`, `uncheck`, `pressKey`, `scrollTo`, `uploadFile`, `switchFrame`, `switchTab`, `handleDialog`, `waitFor`, `assert`, `storeValue`, `screenshot`, `runTest` (R2.2), plus `widget` (adapter operations, R18.3-R18.5) and `script` (Fase 4, R14) *(proposal)*. `options` is a free map per action; common keys are `timeoutMs`, `soft` (R5.5, R8.5), `check` (assert kind, R8.1-R8.2), and `adapter` and `op` for `widget`. `runTest` takes the callee as a workspace path relative to `tests/` without extension; the app rewrites callers when a test is renamed or moved. `enabled` is omitted when true; a disabled step is skipped, never deleted (R2.3).

### Step options by action

Timeout of a step is `options.timeoutMs` (1..=600000), else the test `timeoutMs`, else the workspace default. `options.soft = true` marks a soft-fail step. Placeholders are resolved in `value`, `target.element`, string leaves of `target.locators` and string leaves of `options.args`.

| action | target | value | options |
|---|---|---|---|
| `navigate` | none | absolute URL, scheme `http`, `https`, `file` or `about` | `timeoutMs`, `soft` |
| `click`, `doubleClick`, `rightClick` | required | none | `timeoutMs`, `soft` |
| `hover` | required | none | `timeoutMs`, `soft` |
| `type` | required | text to type (never clears first) | `timeoutMs`, `soft` |
| `clear` | required | none | `timeoutMs`, `soft` |
| `selectOption` | required | option value, else visible label | `timeoutMs`, `soft` |
| `check`, `uncheck` | required | none | `timeoutMs`, `soft` |
| `pressKey` | optional (waits for the element, does not focus it) | `Enter` or `Control+A`; modifiers `Control`, `Shift`, `Alt`, `Meta`; keys `Enter`, `Tab`, `Escape`, `Backspace`, `Delete`, `ArrowUp`, `ArrowDown`, `ArrowLeft`, `ArrowRight`, `Home`, `End`, `PageUp`, `PageDown`, `Space` or one printable character | `timeoutMs`, `soft` |
| `scrollTo` | required | none | `timeoutMs`, `soft` |
| `uploadFile` | required | paths separated by `\|`; relative paths join the workspace root, `..` rejected | `timeoutMs`, `soft` |
| `switchFrame` | optional iframe | `parent`, or empty/`top` when no target | `timeoutMs`, `soft` |
| `switchTab` | none | empty/`latest`, a zero-based index, or `url:<text>` | `timeoutMs`, `soft` |
| `handleDialog` | none | `accept` (default) or `dismiss`; arms the NEXT dialog, place before the opening step | `text` (prompt answer), `timeoutMs`, `soft` |
| `waitFor` | required when `kind` is `element` | `url`: the text to match; `time`: milliseconds 0..=600000 | `kind` (required: `element`, `url`, `networkIdle`, `time`), `state` (`attached`, `visible` default, `hidden`, `detached`), `match` (`equals` default, `contains`, `matches`), `quietMs` (default 500), `timeoutMs`, `soft` |
| `assert` | required for element checks | expected value for `textEquals`, `textContains`, `valueEquals`, `attributeEquals`, `count`, `urlEquals`, `urlMatches`, `titleEquals`, `titleContains` | `check` (required: `exists`, `notExists`, `visible`, `hidden`, `enabled`, `disabled`, `textEquals`, `textContains`, `valueEquals`, `attributeEquals`, `checked`, `count`, `urlEquals`, `urlMatches`, `titleEquals`, `titleContains`, `noConsoleErrors`), `attribute` (for `attributeEquals`), `timeoutMs`, `soft` |
| `storeValue` | required | variable name `[A-Za-z_][A-Za-z0-9_]*` | `from` (`text` default, `value`, `attribute`), `attribute`, `timeoutMs`, `soft` |
| `screenshot` | none | none | `timeoutMs`, `soft` |
| `runTest` | none | test path relative to `tests/`, no extension | `args` (object overriding the callee `params`), `soft` |
| `widget`, `script` | none | none | fail with `UNSUPPORTED_ACTION` until Fase 4 |

Locator shapes (R4.3):

| `kind` | Fields |
|---|---|
| `testid` | `value` (attribute taken from `settings.testIdAttribute`) |
| `role` | `role`, `name` (accessible name), optional `exact` |
| `label`, `text`, `placeholder` | `value`, optional `exact` |
| `css`, `xpath` | `value` |
| `near` | `locator` (the candidate), `anchor` (Target of the element it is near), optional `maxDistancePx` |

### Element: `elements/*.yml`

Key order: `schemaVersion`, `elements` (map of name to entry; entry keys `description`, `locators`).

```yaml
schemaVersion: 1
elements:
  password:
    locators:
      - {kind: label, value: Password}
      - {kind: placeholder, value: Enter your password}
      - {kind: css, value: "input[type=password]"}
  username:
    description: LDAP user name field.
    locators:
      - {kind: label, value: Username}
      - {kind: css, value: "input[name=username]"}
```

This file is `elements/login.yml`; its refs are `login.username` and `login.password`.

### Suite: `suites/*.yml`

Key order: `schemaVersion`, `name`, `tests` or `tagExpression`, `setup`, `teardown`, `environment`, `profile`, `retries`, `failFast`, `workers`.

```yaml
schemaVersion: 1
name: Regression
tagExpression: smoke and not slow
setup: [shared/login-once]
teardown: [shared/cleanup]
environment: staging
profile: edge-headless
retries: 1
failFast: false
workers: auto
```

`tests` is a list of test paths (for example `- login/valid-login`). `workers` is a number or `auto`, derived from CPU count and free memory (R10.3, R12.6). Teardown tests run even after a failure (R10.2).

### Environment: `environments/*.yml`

Key order: `schemaVersion`, `name`, `variables`, `secrets`, `loginRateLimit`.

```yaml
schemaVersion: 1
name: staging
variables:
  baseUrl: https://staging.example.test
  username: qa.user
secrets: [password]
loginRateLimit: {maxLogins: 10, windowSeconds: 60}
```

`secrets` lists names only. Values live in the OS credential store under `noj-test/<workspace id>/<environment>/<name>` *(proposal)* and in `NOJ_TEST_SECRET_<NAME>` environment variables for the CLI when the store is unavailable (R7.5, R11.5). `loginRateLimit` feeds the pre-run warning of R18.8.

## SQLite Schema

One database per workspace at `.noj-test/noj-test.db` *(proposal)*. It sits next to the artifacts it indexes, moves with the workspace folder, and is opened by both the GUI and the CLI (D7). Workspace-scoped tables therefore carry no `workspace_id`. The list of recent workspaces is not in SQLite: it is a small file in the app data folder (R1.2) and the CLI never reads it.

Conventions: tables `STRICT`, plural `snake_case`; event-like primary keys are ULID `TEXT` generated in code, the high-volume `step_results` uses an integer rowid; timestamps `TEXT` ISO-8601 UTC with milliseconds; structured payloads `TEXT` with `CHECK (json_valid(col))`; booleans `INTEGER CHECK (col IN (0, 1))`; enums `TEXT` with `CHECK (col IN (...))`; every foreign key has an explicit `ON DELETE`. Full rules: [database standards](../engineering/database-standards.md#2-sqlite-conventions).

Tables arrive with their epics: `runs`, `run_tests`, `step_results`, `artifacts` with E07 (Fase 1A), `drafts` with E05 (Fase 1B), `locator_health` and `heal_proposals` with E12 (Fase 3). Each is a numbered migration.

### `runs`

| Column | Type | Constraints and notes |
|---|---|---|
| `id` | TEXT | PRIMARY KEY, ULID |
| `kind` | TEXT | NOT NULL, `CHECK (kind IN ('test','suite'))` |
| `target` | TEXT | NOT NULL; test path or suite name at run time |
| `launched_from` | TEXT | NOT NULL, `CHECK (launched_from IN ('gui','cli'))` |
| `environment` | TEXT | NULL |
| `profile` | TEXT | NULL |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('running','passed','failed','errored','cancelled'))` |
| `error` | TEXT | NULL; reason when `errored` (R5.7) |
| `seed` | INTEGER | NULL; seeded mode for dynamic variables (R7.6) |
| `workers` | INTEGER | NOT NULL DEFAULT 1, `CHECK (workers >= 1)` (R10.3) |
| `screenshots` | TEXT | NOT NULL DEFAULT 'failures', `CHECK (screenshots IN ('failures','all'))` (R9.8) |
| `app_version` | TEXT | NOT NULL (R9.6) |
| `browser_name` | TEXT | NOT NULL; unchecked so new drivers need no migration (NFR-10) |
| `browser_version` | TEXT | NOT NULL |
| `rerun_of` | TEXT | NULL, FK `runs(id)` ON DELETE SET NULL (R10.5) |
| `settings_json` | TEXT | NOT NULL, JSON; effective retries, fail-fast mode, timeouts; no secrets |
| `started_at` | TEXT | NOT NULL |
| `finished_at` | TEXT | NULL; `CHECK ((status = 'running') = (finished_at IS NULL))` |

Indexes: `idx_runs_started_at (started_at DESC, id DESC)` default history list and keyset cursor; `idx_runs_kind_target_started_at (kind, target, started_at DESC)` filter by test or suite; `idx_runs_status_started_at (status, started_at DESC)` filter by status (R9.3).

### `run_tests`

| Column | Type | Constraints and notes |
|---|---|---|
| `id` | TEXT | PRIMARY KEY, ULID |
| `run_id` | TEXT | NOT NULL, FK `runs(id)` ON DELETE CASCADE |
| `test_path` | TEXT | NOT NULL; workspace-relative, no extension |
| `test_id` | TEXT | NOT NULL; the `id` from the test file |
| `test_name` | TEXT | NOT NULL; name at run time |
| `role` | TEXT | NOT NULL DEFAULT 'test', `CHECK (role IN ('test','setup','teardown'))` (R10.2) |
| `data_row` | INTEGER | NOT NULL DEFAULT 0, `CHECK (data_row >= 0)`; 0 means no data file, rows are 1-based (R7.4) |
| `data_label` | TEXT | NULL; scenario text for UAT-style rows (R18.9) |
| `attempt` | INTEGER | NOT NULL DEFAULT 1, `CHECK (attempt >= 1)` (R5.5) |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('running','passed','failed','errored','skipped','cancelled'))` |
| `flaky` | INTEGER | NOT NULL DEFAULT 0, 0/1; set on a passing attempt greater than 1 (R9.7) |
| `error` | TEXT | NULL |
| `started_at` | TEXT | NOT NULL |
| `finished_at` | TEXT | NULL |
| `duration_ms` | INTEGER | NULL |

Constraint: `UNIQUE (run_id, role, test_path, data_row, attempt)`.

Indexes: `idx_run_tests_run_id (run_id, test_path)` run view; `idx_run_tests_test_path_started_at (test_path, started_at DESC)` per-test history and flakiness rate over the last N runs (R9.7).

### `step_results`

| Column | Type | Constraints and notes |
|---|---|---|
| `id` | INTEGER | PRIMARY KEY |
| `run_test_id` | TEXT | NOT NULL, FK `run_tests(id)` ON DELETE CASCADE |
| `seq` | INTEGER | NOT NULL, `CHECK (seq >= 1)`; execution order inside the RunTest, called tests included |
| `parent_seq` | INTEGER | NULL; `seq` of the `runTest` step that called this step (R2.7) |
| `test_path` | TEXT | NOT NULL; file the step lives in (differs from the RunTest's when called) |
| `step_id` | TEXT | NOT NULL; step `id` in that file |
| `action` | TEXT | NOT NULL |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('passed','failed','errored','skipped'))` |
| `soft` | INTEGER | NOT NULL DEFAULT 0, 0/1; failure was soft and the test continued (R5.5, R8.5) |
| `healed` | INTEGER | NOT NULL DEFAULT 0, 0/1; a lower-ranked locator won (R16.1) |
| `locator_json` | TEXT | NULL, JSON; resolved locator and its rank (R5.1) |
| `value_masked` | TEXT | NULL; resolved value with secrets replaced |
| `error_json` | TEXT | NULL, JSON; code, message, expected, actual, masked (R8.3) |
| `diagnostics_json` | TEXT | NULL, JSON; page URL, DOM snippet, console and network errors since the previous step (R5.3, R15.4). The screenshot is not stored here; it is an `artifacts` file |
| `started_at` | TEXT | NOT NULL |
| `duration_ms` | INTEGER | NOT NULL |

Constraint: `UNIQUE (run_test_id, seq)` (also serves the FK and the timeline order).

### `artifacts`

| Column | Type | Constraints and notes |
|---|---|---|
| `id` | TEXT | PRIMARY KEY, ULID |
| `run_test_id` | TEXT | NOT NULL, FK `run_tests(id)` ON DELETE CASCADE |
| `step_result_id` | INTEGER | NULL, FK `step_results(id)` ON DELETE CASCADE |
| `kind` | TEXT | NOT NULL, `CHECK (kind IN ('screenshot','video','download'))`; `video` only if OP-5 resolves in favor |
| `rel_path` | TEXT | NOT NULL UNIQUE; relative to `.noj-test/artifacts/`, `/` separators. As built (E07) a flat file name `<run_test_id>-<seq>.png`, no subdirectories |
| `bytes` | INTEGER | NOT NULL |
| `created_at` | TEXT | NOT NULL |

Indexes: `idx_artifacts_run_test_id (run_test_id)`; `idx_artifacts_step_result_id (step_result_id)`.

### `drafts`

Recorder output saved before the user names the test (R3.7). A draft is deleted when its test file is written.

| Column | Type | Constraints and notes |
|---|---|---|
| `id` | TEXT | PRIMARY KEY, ULID |
| `name` | TEXT | NULL |
| `start_url` | TEXT | NOT NULL |
| `profile` | TEXT | NULL |
| `steps_json` | TEXT | NOT NULL, JSON array of Steps |
| `elements_json` | TEXT | NOT NULL, JSON array of captured Elements with all candidate locators (R3.3) |
| `created_at` | TEXT | NOT NULL |
| `updated_at` | TEXT | NOT NULL |

Index: `idx_drafts_updated_at (updated_at DESC)`.

### `locator_health`

| Column | Type | Constraints and notes |
|---|---|---|
| `element_ref` | TEXT | NOT NULL; `<file-stem>.<name>` |
| `locator_hash` | TEXT | NOT NULL; hash of canonical `kind` plus fields |
| `locator_json` | TEXT | NOT NULL, JSON |
| `successes` | INTEGER | NOT NULL DEFAULT 0 |
| `failures` | INTEGER | NOT NULL DEFAULT 0 |
| `last_success_at` | TEXT | NULL |
| `last_failure_at` | TEXT | NULL |
| `last_error` | TEXT | NULL |

Primary key `(element_ref, locator_hash)`. Index: `idx_locator_health_last_failure_at (last_failure_at DESC)` for the unstable-elements list (R16.4). Rows are not cascaded from runs; they are cleared per element on delete or rename in the app.

### `heal_proposals`

| Column | Type | Constraints and notes |
|---|---|---|
| `id` | TEXT | PRIMARY KEY, ULID |
| `run_id` | TEXT | NOT NULL, FK `runs(id)` ON DELETE CASCADE |
| `step_result_id` | INTEGER | NOT NULL, FK `step_results(id)` ON DELETE CASCADE |
| `element_ref` | TEXT | NULL; NULL for an inline target |
| `source` | TEXT | NOT NULL, `CHECK (source IN ('fallback','similarity'))` (R16.2, R16.3) |
| `from_locator_json` | TEXT | NOT NULL, JSON |
| `to_locator_json` | TEXT | NOT NULL, JSON |
| `confidence` | REAL | NULL, `CHECK (confidence BETWEEN 0 AND 1)`; set for `similarity` only |
| `state` | TEXT | NOT NULL DEFAULT 'pending', `CHECK (state IN ('pending','accepted','dismissed'))` |
| `created_at` | TEXT | NOT NULL |
| `decided_at` | TEXT | NULL |

Indexes: `idx_heal_proposals_run_id (run_id)`; `idx_heal_proposals_step_result_id (step_result_id)`. A `similarity` proposal is never applied without `state = 'accepted'` (R16.3).

## Widget Adapters

A WidgetAdapter is code, registered by id in `noj-engine`; it has no file or table. Each adapter provides: a detector (does this DOM node belong to the library), replay operations used by `widget` steps, and recorder hooks that emit those steps instead of coordinates or calendar clicks (R18.3, R18.4). Initial set, owned by E16: `ag-grid`, `mat-datepicker`, `primeng-calendar`, `multi-date-picker`, `overlay` (dialogs, menus, snackbars, select panels rendered outside the component root, R18.5) *(proposal)*.

- Replay never auto-detects: a `widget` step names its `adapter` and `op`, so the same file runs the same way in GUI and CLI (D7).
- Adapters go through the `BrowserDriver` port and the same auto-wait as core actions (D10); they add no driver calls of their own.
- Adding an adapter or operation adds a registry entry and tests; the step schema does not change (NFR-10).
