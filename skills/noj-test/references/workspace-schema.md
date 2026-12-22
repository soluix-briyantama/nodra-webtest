# Nodra - NOJ Test Workspace Schema Reference

All YAML files use `schemaVersion: 1` and camelCase keys. Unknown keys are preserved on round-trip. Workspace and test `id` values are 26-character Crockford Base32 ULIDs (e.g. `01JF3Q8Y2K7M5N9R4T6V8W0XZB`).

## Directory Layout

```text
<workspace>/
  noj-test.workspace.yml   # Workspace manifest, settings, variables, secret names, inline profiles
  tests/                   # Test files: tests/<path>.yml (referenced as <path> without .yml)
  elements/                # Shared element repositories: elements/<file>.yml (referenced as <file>.<name>)
  suites/                  # Suite definitions: suites/<name>.yml
  environments/            # Environment overrides: environments/<name>.yml
  data/                    # Optional CSV/JSON data-driven test files
  baselines/               # Visual diff baseline PNGs for screenshotMatches assertions
  .noj-test/               # Local run history, SQLite DB, traces, artifacts (gitignore this folder)
```

> **Browser profiles live inline** under `profiles:` in `noj-test.workspace.yml`. There is **no** `profiles/*.yml` directory.

## Minimal Valid YAML Templates

### `noj-test.workspace.yml`

```yaml
schemaVersion: 1
id: 01JF3Q8Y2K7M5N9R4T6V8W0XZB
name: Example Workspace
settings:
  testIdAttribute: data-testid
  timeoutMs: 10000
  defaultEnvironment: staging
  defaultProfile: chrome-headless
variables:
  base_url: https://example.com
secrets:
  - demo_password
profiles:
  chrome-headless:
    browser: chrome
    headless: true
    viewport:
      width: 1280
      height: 720
```

### `tests/smoke.yml`

```yaml
schemaVersion: 1
id: 01JF3Q8Y2K7M5N9R4T6V8W0XZC
name: Smoke Navigation
tags:
  - smoke
steps:
  - id: s1
    action: navigate
    value: "{{base_url}}"
  - id: s2
    action: assert
    value: Example Domain
    options:
      check: titleContains
```

### `elements/login.yml`

Referenced in steps via `target: { element: login.submit_btn }` (`<file>.<name>`, ASCII letters/digits/`_`/`-` only):

```yaml
schemaVersion: 1
elements:
  submit_btn:
    description: Primary login button
    locators:
      - kind: testid
        value: login-submit
      - kind: role
        role: button
        name: Sign in
```

### `suites/smoke.yml`

A suite must specify **either** `tests` **or** `tagExpression` (never both, never neither). Suite names are 1..64 chars of `[A-Za-z0-9_-]`.

```yaml
schemaVersion: 1
name: smoke
tagExpression: smoke AND !flaky
environment: staging
profile: chrome-headless
workers: auto
retries: 1
failFast: false
```

Explicit test list alternative:

```yaml
schemaVersion: 1
name: core
tests:
  - smoke
  - auth/login
setup: hooks/setup
teardown: hooks/teardown
workers: 2
```

### `environments/staging.yml`

Environment names are 1..64 chars of `[A-Za-z0-9_-]`. `baseUrl` is exposed as `{{base_url}}` unless overridden by `variables.base_url`.

```yaml
schemaVersion: 1
name: staging
baseUrl: https://staging.example.com
variables:
  tenant: demo
secrets:
  - api_token
loginRateLimit:
  maxLogins: 5
  windowSeconds: 60
```

## Actions (`ActionKind`, 24 total)

Step fields: `id` (required string), `action` (required `ActionKind`), `target` (optional `{ element }` or `{ locators: [...] }`), `value` (optional scalar string/number/bool), `options` (optional map), `enabled` (optional bool, default `true`).

| Action | Target Required | Purpose |
|---|---|---|
| `navigate` | No | Navigate to URL in `value` |
| `click` | Yes | Left-click target element |
| `doubleClick` | Yes | Double-click target element |
| `rightClick` | Yes | Context-click target element |
| `hover` | Yes | Move pointer over target element |
| `type` | Yes | Type text from `value` into target element |
| `clear` | Yes | Clear input value of target element |
| `selectOption` | Yes | Select `<select>` option by `value` |
| `check` | Yes | Check checkbox/radio target |
| `uncheck` | Yes | Uncheck checkbox target |
| `pressKey` | No | Press keyboard key specified in `value` (e.g. `Enter`) |
| `scrollTo` | Yes | Scroll target element into view |
| `uploadFile` | Yes | Upload file path(s) from `value` into file input |
| `switchFrame` | No | Switch into an iframe or back to main frame |
| `switchTab` | No | Switch active browser tab |
| `handleDialog` | No | Accept or dismiss JS alert/confirm/prompt dialog |
| `waitFor` | Only when `options.kind == "element"` | Wait for element, URL, network idle, or fixed time |
| `assert` | Depends on `options.check` (see below) | Assert element or page condition |
| `storeValue` | Yes | Extract element text/value into a variable |
| `screenshot` | No | Capture page or element screenshot |
| `runTest` | No | Invoke another test file by path in `value` (supports `params`) |
| `pause` | No | Interactive GUI pause (fails in headless `noj-cli` with `UnsupportedAction`) |
| `widget` | Yes | Composite widget action (readable/writable schema action) |
| `script` | No | Execute sandboxed QuickJS script (requires `--allow-scripts` or trusted workspace) |

## Assertions (`AssertCheck`, `options.check`, 18 total)

### Element Checks (target required — 12)

| `options.check` | Checks |
|---|---|
| `exists` | Element exists in DOM |
| `notExists` | Element does not exist in DOM |
| `visible` | Element is visible |
| `hidden` | Element is hidden or absent |
| `enabled` | Element is enabled |
| `disabled` | Element is disabled |
| `textEquals` | Element text equals `value` |
| `textContains` | Element text contains `value` |
| `valueEquals` | Input/control value equals `value` |
| `attributeEquals` | Element attribute equals `value` |
| `checked` | Checkbox/radio is checked |
| `count` | Matching element count equals `value` |

### Page Checks (no target required — 6)

| `options.check` | Checks |
|---|---|
| `urlEquals` | Current page URL equals `value` |
| `urlMatches` | Current page URL matches regex in `value` |
| `titleEquals` | Document title equals `value` |
| `titleContains` | Document title contains `value` |
| `noConsoleErrors` | No console errors recorded (fails on browsers without console capture, such as Firefox and Safari) |
| `screenshotMatches` | Visual diff against baseline in `baselines/` |

## Waits (`WaitKind`, `options.kind`, 4 total)

| `options.kind` | Target Required | Description |
|---|---|---|
| `element` | Yes | Wait until target element satisfies state |
| `url` | No | Wait until URL matches `value` |
| `networkIdle` | No | Wait for network requests to settle |
| `time` | No | Wait fixed milliseconds in `value` |

## Locators (`LocatorKind`, 8 total, default stability order)

Default resolution order (`settings.locatorOrder` can reorder):

| Priority | `kind` | Payload Fields |
|---|---|---|
| 1 | `testid` | `value` (matched against `settings.testIdAttribute`, default `data-testid`) |
| 2 | `role` | `role`, optional `name`, optional `exact: true` |
| 3 | `label` | `value`, optional `exact: true` |
| 4 | `placeholder` | `value`, optional `exact: true` |
| 5 | `text` | `value`, optional `exact: true` |
| 6 | `css` | `value` (CSS selector; avoid generated class hashes and >4 combinators) |
| 7 | `xpath` | `value` (XPath expression; avoid positional `[1]` indexing) |
| 8 | `near` | Spatial locator relative to an anchor element |

## Browser Profiles (`profiles.<name>` in `noj-test.workspace.yml`)

Profile names: 1..64 chars of letters, digits, space, `.`, `-`, `_`.

| Field | Type / Values | Notes |
|---|---|---|
| `browser` | `chrome` \| `edge` \| `firefox` \| `safari` | Default auto-detects Chrome/Edge |
| `headless` | `bool` | Absent = headed in GUI; `noj-cli` defaults `headless: true` unless explicitly `false` |
| `viewport` | `{ width, height }` | Each `100..=10000` px |
| `device` | `iPhone 14` \| `Pixel 7` \| `iPad Air` \| `Galaxy S20` | Overrides `viewport` |
| `locale` | BCP-47 tag (e.g. `en-US`) | Browser locale emulation |
| `timezone` | IANA zone (e.g. `Asia/Jakarta`) | Timezone emulation |
| `geolocation` | `{ latitude, longitude }` | `-90..=90`, `-180..=180` |
| `permissions` | Map of `camera`, `microphone`, `notifications`, `clipboard` → `allow` \| `deny` | Permission overrides |
| `flags` | List of `--...` CLI flags | See forbidden/risky flags below |
| `proxy` | `http://host:port` (`http`, `https`, `socks4`, `socks5`) | Must not contain credentials (`@`) |
| `userDataDir` | Absolute path | Persistent, non-portable; warns if set |

### Forbidden & Risky `flags`

- **Forbidden (validation error)**:
  - Debug port exposure: `--remote-debugging-port`, `--remote-debugging-address`, `--remote-debugging-pipe`, `--remote-allow-origins`
  - Managed by profile fields: `--user-data-dir`, `--headless`, `--proxy-server`
- **Risky (validation warning)**: `--disable-web-security`, `--load-extension`, `--disable-extensions-except`, `--no-sandbox`, `--ignore-certificate-errors`, `--allow-running-insecure-content`, `--disable-site-isolation-trials`
