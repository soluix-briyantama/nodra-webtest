# Nodra - NOJ Test CLI Reference (`noj-cli`)

- **Binary**: `noj-cli` (`noj-cli.exe` on Windows)
- **Clap display name**: `noj-cli` (`--help` prints `noj-cli`)
- **Subcommands**: `list`, `validate`, `run` (a subcommand is required)

## Subcommands

### `noj-cli list <workspace>`

Lists the workspace name, all tests (`<path> — <name>`), environments, and suites to `stdout`.

- Exits `0` on success, `2` if the workspace cannot be opened or has an unsupported `schemaVersion`.

### `noj-cli validate <workspace>`

Validates every test and suite in the workspace without launching a browser.

- Prints `Validation passed (<N> test(s)).` to `stdout` and exits `0` when valid.
- Prints each error and `Validation failed with <N> error(s).` to `stderr` and exits `2` when invalid.

### `noj-cli run <workspace> <selection> [options]`

Runs a single test, a named suite, or all tests matching a tag expression.

**Selection rule (strict XOR)**: specify **exactly one** of `--test`, `--suite`, or `--tag`. Passing zero or more than one exits `2`.

| Flag | Value | Default | Description |
|---|---|---|---|
| `<workspace>` | `PATH` | *(required)* | Path to workspace folder containing `noj-test.workspace.yml` |
| `--test` | `PATH` | — | Test path relative to `tests/`, without `.yml` (e.g. `auth/login`) |
| `--suite` | `NAME` | — | Suite name from `suites/<name>.yml` |
| `--tag` | `EXPR` | — | Tag expression (`AND`/`&&`/space/comma, `OR`/`\|\|`, `!tag`/`NOT tag`) |
| `--env` | `NAME` | Workspace/suite default | Environment name from `environments/<name>.yml` |
| `--profile` | `NAME` | Suite `profile`, else workspace `defaultProfile` | Inline profile name from `noj-test.workspace.yml` (`headless` defaults to `true` in CLI unless explicitly `false` in the profile) |
| `--data` | `PATH` | — | Workspace-relative CSV or JSON data file for data-driven rows |
| `--workers` | `N` | Suite `workers` / auto | Max parallel workers (`u32`) for `--suite` / `--tag` runs |
| `--var` | `KEY=VALUE` | — | CLI variable override (repeatable; highest precedence) |
| `--record-video` | *(flag)* | `false` | Record video on failure via local `ffmpeg`. Secrets are hidden in the video; if one cannot be hidden, no video is saved |
| `--allow-scripts` | *(flag)* | `false` | Allow executing sandboxed QuickJS `script` steps (SEC-57); without it, tests containing `script` steps fail fast with exit `2` |
| `--report-html` | `PATH` | — | Export HTML report to `PATH` (**`--test` runs only**) |
| `--report-junit` | `PATH` | — | Export JUnit XML report to `PATH` (**`--test` runs only**) |
| `--report-json` | `PATH` | — | Export JSON report to `PATH` (**`--test` runs only**) |
| `--verbose` | *(flag)* | `false` | Print step start, per-step status/duration, and finish events to `stderr` |

With `--tag`, a test file that cannot be loaded stops the run with exit `2`; it is not skipped. Run `validate` first.

## Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success (`list`/`validate` succeeded, or `run` passed with no orphan browsers left alive) |
| `1` | Test or suite **failed** (assertion or step failure) |
| `2` | Usage, configuration, validation, missing test/suite/env/profile/data file, zero matched tests, unsupported `schemaVersion`, or blocked `script` step (missing `--allow-scripts`) |
| `3` | Browser detection/launch/connection error, WebDriver failure, report export I/O error, panicked or cancelled run (`Ctrl+C`), or orphan browser process still alive at exit |

## Environment Variables

| Variable | Purpose |
|---|---|
| `NOJ_TEST_SECRET_<UPPER_NAME>` | Supplies the runtime value for a declared secret (checked alongside OS keyring; secret name is uppercased) |
| `NOJ_TEST_GECKODRIVER` | Explicit path to `geckodriver` binary when running Firefox profiles (otherwise resolved from `PATH`) |

## Output Streams & Reports

- **`stdout`**: structured listings (`list`) and validation success summary (`validate`).
- **`stderr`**: all `error:` and `warning:` diagnostics, plus `--verbose` step progress (`[start]`, `  [Status] #seq step_id (Action) Nms`, `[done]`).
- **Reports**: `--report-html`, `--report-junit`, and `--report-json` export from the recorded run in `.noj-test/` after a `--test` run completes. They are not emitted for `--suite` or `--tag` runs.
