# Handling Captcha & MFA Gates (R18.10 / SEC-82)

Testlite does **not** bypass, solve, or evade captchas or bot-detection gates. Instead, use one of three supported routes depending on whether the test runs in CI or interactively:

## 1. Reuse Saved `storageState` (Recommended for CI)

Authenticate once in a setup flow or interactive session, persist the authenticated browser storage state (`storageState`), and reuse it across downstream tests so the captcha/login gate is skipped cleanly without re-triggering challenges.

## 2. Use a Non-Captcha Test Environment

Configure a dedicated staging or test environment where captcha challenges are disabled for authorized test accounts or internal networks, and select it via the Testlite environment switcher or `--env` CLI flag.

## 3. Interactive Manual-Step Pause (`pause` Action)

For interactive desktop runs where a human must complete a captcha or MFA prompt:

1. Add a step with `action: pause` and an optional prompt in `value` (for example, `"Complete the captcha in the browser, then click Resume"`).
2. Run the test from the Testlite UI. Execution pauses at the `pause` step and displays a banner with your prompt and a **Resume** button.
3. Complete the manual step in the browser window, then click **Resume** (or press `F5`) to continue the remaining steps.

> **Headless CLI behavior:** `pause` steps fail immediately in headless CLI runs (`testlite run`) with an actionable error message rather than hanging CI pipelines. Switch to Route 1 (`storageState`) or Route 2 (non-captcha test environment) for unattended runs.
