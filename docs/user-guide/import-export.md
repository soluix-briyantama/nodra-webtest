# Import & Export (E11)

## Selenium IDE (`.side`) Import

Paste or load a Selenium IDE `.side` JSON file in **Import / Export → Selenium IDE (.side)**.
noj-test previews every mapped test, lists any unmapped commands with their index and reason (never silently dropped), and asks for per-file overwrite confirmation if a target file already exists.

## Katalon Best-Effort Import — Supported Command Table

Katalon Groovy scripts (`WebUI.<keyword>(...)`) are parsed best-effort. Every unrecognized `WebUI.*` call is reported in the unmapped table.

| Katalon `WebUI.*` Keyword | noj-test Action |
|---|---|
| `navigateToUrl` | `navigate` |
| `click` | `click` |
| `doubleClick` | `doubleClick` |
| `rightClick` | `rightClick` |
| `setText` | `type` |
| `setEncryptedText` | `type` with `{{secret_placeholder}}` (bind secret in noj-test Secrets) |
| `selectOptionByLabel` / `selectOptionByValue` | `selectOption` |
| `check` / `uncheck` | `check` / `uncheck` |
| `sendKeys` | `pressKey` |
| `verifyElementPresent` / `verifyElementNotPresent` | `assert` (`exists` / `notExists`) |
| `verifyElementVisible` | `assert` (`visible`) |
| `verifyElementText` | `assert` (`textEquals`) |
| `waitForElementVisible` | `waitFor` (`element`) |
| `delay` | `waitFor` (`time`) |
| `scrollToElement` | `scrollTo` |
| `uploadFile` | `uploadFile` |
| `switchToFrame` | `switchFrame` |
| `switchToWindowIndex` | `switchTab` |

## Lossy Code Snippet Export

From the Test Editor header, export any test to **Playwright TypeScript** or **Selenium Python**.
Snippet export is explicitly **lossy**: a disclaimer header is included and any noj-test-specific steps (`widget`, `script`, `pause`) are listed in the skipped-steps report.

## Workspace Zip Export & Import

- **Export Zip** archives `noj-test.workspace.yml` plus `tests/`, `elements/`, `suites/`, `environments/`, `data/`, and `baselines/`.
- `.noj-test/` (SQLite history, artifacts, drafts) and secret values are **never** exported.
- **Import Zip** rejects path traversal (`..`), absolute paths, `.noj-test/` entries, and archives exceeding 100 MiB uncompressed or 5,000 files, and requires explicit per-file overwrite confirmation for any conflicting paths.
