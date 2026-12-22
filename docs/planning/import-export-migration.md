# Improvement: two-way migration with Katalon and Selenium

**Status:** proposed, not approved for implementation.

## Goal

Users moving from Katalon or Selenium can import their existing tests into noj-test, and can export back to the original format.

## Current state

| Format | Import | Export |
|---|---|---|
| Selenium IDE (`.side`) | Yes | No |
| Selenium code (Python/Java) | No | Python snippet only (lossy) |
| Katalon | One pasted Groovy script | No |

See [import-export](../user-guide/import-export.md) for what ships today.

## Gaps in the Katalon import

Found by reading `crates/noj-core/src/import/katalon.rs`:

- `findTestObject('...')` becomes a placeholder CSS selector `[data-katalon-object="..."]`, because Object Repository (`.rs`) files are not read. Imported tests that use it cannot run without manual selector work.
- The parser is line-based. Helper functions, loops, `if` and `try/catch` are not followed.
- A variable passed as a test object (`WebUI.click(object)`) becomes a literal CSS selector `object`.
- Objects built in code (`new TestObject().addProperty('xpath', ...)`) lose their XPath.
- Data files, profiles and test suites are not imported.

## Proposed order

1. **Import a Katalon project folder:** test cases, Object Repository (real selectors), data files, profiles, suites.
2. **Export to a Katalon project.**
3. **Export Selenium IDE `.side`.**
4. **Import Selenium code**, only if users actually have it.

## Constraints

- Source files are never modified. Keep the existing preview and per-file overwrite confirmation.
- Never silently drop anything: every unconverted item is reported with file and line.
- Free-form Groovy (and Selenium code) is best-effort only; no full language interpreter.
- Round trips are not identical. Export lists what could not be carried over.
- Passwords found in scripts or data files must become secret placeholders, never plain values in the workspace.

## Open question

Do Selenium users mostly have `.side` files or Python/Java WebDriver code? `.side` import already exists, so only export is missing. Code needs a new importer and is much more work.

## Acceptance for step 1

- A Katalon project using Object Repository imports with its real selectors and runs without editing them.
- Unsupported constructs appear in the import report.
- Covered by a small sample project fixture with no real URLs, accounts or data.
