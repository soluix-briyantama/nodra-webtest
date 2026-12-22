---
name: noj-test
description: Use when working with Nodra - NOJ Test (noj-test / noj-cli), a noj-test.workspace.yml project, or recording, authoring, validating, and running browser UI tests in YAML, importing Selenium IDE (.side) or Katalon scripts, managing visual diff baselines, locator self-healing, or sandboxed QuickJS script steps.
---

# Nodra - NOJ Test (`noj-test` / `noj-cli`)

## Overview

**Nodra - NOJ Test** is a lightweight, offline-first browser UI test runner with a desktop GUI (`noj-test.exe`) and a headless CLI (`noj-cli.exe`).

- **Git-friendly YAML workspace**: tests, reusable elements, suites, environments, and browser profiles live as plain YAML files anchored by `noj-test.workspace.yml`.
- **No bundled browser or JVM**: drives installed Google Chrome or Microsoft Edge directly over CDP, and Mozilla Firefox (`geckodriver`) or Apple Safari (`safaridriver`) over W3C WebDriver.
- **Built-in resilience**: auto-waiting, multi-locator fallback with local-only self-healing, visual diff baselines (`baselines/`), `.side` / Katalon import, and sandboxed QuickJS `script` steps.

## First-Time User Quick Start

1. **Download from GitHub Releases**:
   - **Desktop GUI + CLI (Windows x64)**: install `Nodra-NOJ-Test_<ver>_x64-setup.exe` (per-user, no admin prompt; includes `noj-cli.exe` and adds it to user `PATH`; offers to install `ffmpeg`, needed only for video recording) or unzip `Nodra-NOJ-Test_<ver>_x64_portable.zip` (self-contained folder, includes a copy of this skill).
   - **Standalone Headless CLI (Windows x64)**: unzip `noj-cli_<ver>_x64.zip` and add `noj-cli.exe` to `PATH` (for CI or CLI-only setups).
2. **Create or open a workspace**: launch `noj-test.exe` and open a folder (creates `noj-test.workspace.yml`), or author `noj-test.workspace.yml` and `tests/smoke.yml` using `references/workspace-schema.md`.
3. **Author or record a test**: record steps directly against Chrome/Edge in the GUI, import `.side`/Katalon suites, or edit `tests/**/*.yml` in any editor.
4. **Run**: click **Run** in the GUI or execute headlessly with `noj-cli validate <workspace>` followed by `noj-cli run <workspace> --test smoke`.

## AI Agent Operating Loop

Follow this loop whenever inspecting, authoring, or running tests in a Nodra workspace:

1. **Inspect the workspace**:
   ```bash
   noj-cli list <workspace>
   ```
   Lists the workspace name, available test paths (without `.yml`), environments, and suites.

2. **Author or edit YAML files directly**:
   Edit `noj-test.workspace.yml`, `tests/**/*.yml`, `elements/*.yml`, `suites/*.yml`, and `environments/*.yml` according to `references/workspace-schema.md`. Keep `schemaVersion: 1` and valid 26-character Crockford ULIDs for workspace and test `id` fields.

3. **Validate before every run**:
   ```bash
   noj-cli validate <workspace>
   ```
   - Exit `0`: all tests and suites are valid.
   - Exit `2`: schema or validation errors printed to `stderr`. Fix all reported issues before running.

4. **Execute headlessly**:
   ```bash
   noj-cli run <workspace> --test <path> \
     [--env <name>] [--profile <name>] [--data <relpath>] \
     [--var KEY=VALUE] [--allow-scripts] \
     [--report-json out.json] [--report-html out.html] [--report-junit out.xml] \
     [--verbose]
   ```
   For suites or tag expressions (exactly one of `--test`, `--suite`, or `--tag` is required):
   ```bash
   noj-cli run <workspace> --suite <name> [--workers N] [--env <name>] [--profile <name>] [--allow-scripts] [--verbose]
   noj-cli run <workspace> --tag "smoke AND !flaky" [--workers N] [--env <name>] [--profile <name>] [--verbose]
   ```

5. **Interpret exit codes and inspect failure evidence**:
   - `0`: test or suite passed.
   - `1`: test or suite failed (assertion or step failure).
   - `2`: usage, config, validation, missing target/profile/env, or restricted `script` error.
   - `3`: browser launch/connection, WebDriver, infrastructure, cancelled run, or orphan-browser cleanup error.
   - For `--test` runs, pass `--report-json <path>` and read the JSON report for step-level failure diagnostics. Note that `--report-html`, `--report-junit`, and `--report-json` apply to `--test` runs only (ignored on `--suite` / `--tag` runs).

## Security & Runtime Rules

- **Secrets**: NEVER write secret values into any YAML file. Declare secret names only under `secrets:` in `noj-test.workspace.yml` or `environments/<name>.yml`, and supply values at runtime via environment variables named `NOJ_TEST_SECRET_<UPPER_NAME>` (or the OS keyring).
- **Sandboxed `script` steps**: QuickJS `script` steps are blocked by default. Pass `--allow-scripts` in `noj-cli run` (without it, `noj-cli` exits `2`) or click **Trust workspace** in the desktop GUI.
- **Captchas & MFA**: NEVER attempt to bypass captchas. Use a saved `storageState`, a dedicated non-captcha test environment, or an interactive GUI `pause` step. Note that `pause` fails in headless `noj-cli` with `UnsupportedAction`.
- **WebDriver prerequisites**:
  - **Firefox**: requires `geckodriver` on `PATH` or pointed to by `NOJ_TEST_GECKODRIVER`.
  - **Safari**: macOS only; requires running `safaridriver --enable` once.

## References

- Workspace layout, YAML templates, actions, assertions, waits, locators, and browser profiles: `references/workspace-schema.md`
- Complete `noj-cli` subcommands, flags, defaults, exit codes, and environment variables: `references/cli-reference.md`
