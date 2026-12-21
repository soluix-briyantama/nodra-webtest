# Security Standards

Rules that keep a local, offline test tool from becoming an attack path. Requirement text: [requirements](../product/requirements.md). Stack choices: [tech stack](../architecture/tech-stack.md). File and table shapes: [domain model](../architecture/domain-model.md). Persistence rules: [database standards](database-standards.md). Names and values marked *(proposal)* are fixed by the owning epic's design (D11). `SEC-n` is a rule in this document; `SEC-Tn` is a threat.

## 1. Scope and Principles

noj-test runs on the QA engineer's laptop, drives a real browser, and loads text files that other people write. There is no server, no account, and no telemetry (D8), so the attack surface is: web pages the tests visit, workspace files from Git or zip, the local CDP endpoint, the Tauri IPC boundary, and stored credentials.

| # | Principle | Source |
|---|---|---|
| SEC-1 | Web pages, workspace files, and downloaded files are untrusted input; everything crossing into Rust is validated as data, never executed | D4 |
| SEC-2 | Least privilege: the UI WebView gets a command allowlist, the browser gets a temporary profile, scripts get nothing | R6.2, R14.1, NFR-7 |
| SEC-3 | Secrets exist in one place (OS credential store) and are masked at one choke point before output | R1.6, R7.5 |
| SEC-4 | No network traffic except what tests drive and what the user triggers | D8, R17.4 |
| SEC-5 | Automated defenses are never bypassed: noj-test does not solve or evade captchas | D12, R18.10 |
| SEC-6 | A security rule that cannot be tested is not done; each rule in section 12 names its check | D11 |

Phase notes: Fase 1A tests contain no secrets (R1.6), so masking (section 6) and the keyring ship in Fase 1B (R7.5). The captcha policy applies from Fase 3 (R18.10). The script sandbox and restricted mode ship in Fase 4 (R14).

## 2. Threat Model

### Trust zones

```mermaid
flowchart LR
  subgraph Trusted["Trusted: noj-test process"]
    UI["Svelte UI (WebView)"]
    HOST["src-tauri host"]
    ENG["noj-engine / noj-driver / noj-store"]
  end
  subgraph Semi["Semi-trusted: user machine"]
    KEY[("OS credential store")]
    WS[/"Workspace folder (Git)"/]
    DB[(".noj-test/ SQLite and artifacts")]
  end
  subgraph Untrusted["Untrusted"]
    BR["Chrome / Edge page content"]
    NET["Websites, redirects, downloads"]
  end
  UI -- IPC allowlist --> HOST --> ENG
  ENG -- "CDP loopback WebSocket" --> BR
  BR -- "recorder binding (data only)" --> ENG
  BR --- NET
  ENG --> KEY
  ENG --> WS
  ENG --> DB
```

| Zone | Trust | Why |
|---|---|---|
| noj-test process (UI, host, engine) | Trusted | Our code; the UI is a local bundle with no remote content |
| Browser page content | Untrusted | The tested site, third-party scripts, ads, and any redirect target can run arbitrary JS and craft any DOM |
| Recorder bridge payloads | Untrusted | The binding is callable by page JS, so a hostile page can forge recorder events (D6) |
| Workspace files | Untrusted until opened by the user; a cloned repo may be hostile | Shared through Git or zip (R1, R13.4) |
| Data files, downloads, uploads | Untrusted | CSV or JSON rows and files the site serves (R7.4, R18.6) |
| OS credential store | Trusted storage | Access is by OS user, not by noj-test |
| Other local processes of the same user | Out of scope | A process running as the same user can read user files and process memory; the controls here reduce exposure, they do not defend against it |

### Threats

| ID | Threat | Entry | Impact | Controls | Epic |
|---|---|---|---|---|---|
| SEC-T1 | Local or remote process connects to the CDP port and drives the browser | Open debug port | Full control of the test session, cookies, page data | Section 3 | E03, E04 |
| SEC-T2 | Hostile page forges recorder events or floods the bridge | Page JS calls the binding | Poisoned draft steps, UI injection, memory growth | Section 4 | E05 |
| SEC-T3 | Page text or DOM shown in the UI executes script in the WebView | Recorded names, error text, DOM snippets (R5.3) | IPC access from page-controlled content | Sections 4 and 5 | E02, E05, E07 |
| SEC-T4 | UI compromise calls arbitrary host commands | WebView XSS | File read or write, process spawn | Section 5 | E00, E01 |
| SEC-T5 | Secret written to workspace, DB, artifact, log, or report | Variable value, typed text, page echo | Credential leak through Git or a shared report | Sections 6 and 10 | E08, E07 |
| SEC-T6 | Saved login state leaks | R18.7 state file, persistent profile | Session takeover | Section 7 | E09, E15 |
| SEC-T7 | Malicious workspace runs code or exfiltrates secrets | Script step, launch flags, proxy, a navigate step to an attacker host that receives `{{password}}` | Code execution, credential theft | Sections 8 and 13 | E13, E01 |
| SEC-T8 | Workspace file name or path escapes the workspace | `..`, absolute path, symlink, zip entry | Read or overwrite files outside the workspace | Section 9 | E01, E11 |
| SEC-T9 | Captcha bypass tooling added or implied | Feature request | Terms-of-service and legal exposure, tool misuse | Section 11 | E15 |
| SEC-T10 | Tampered installer or dependency | Supply chain | Code execution on every user machine | Section 14 | E14 |

Out of scope for this model: a malicious browser binary, a compromised OS, a malicious system WebView, and physical access. The tested site is untrusted for content but is the intended target of the tests; noj-test does not sandbox the browser beyond the temporary profile.

## 3. CDP Endpoint

The CDP socket is full remote control of a browser. It is local plumbing, not an interface.

| Rule | Detail |
|---|---|
| SEC-7 Loopback only | Launch with `--remote-debugging-port=0` and never `--remote-debugging-address`; the browser binds 127.0.0.1 only. The engine never passes a flag that opens the port to other hosts |
| SEC-8 Random port | The OS picks the port; the engine reads it from `DevToolsActivePort` in the noj-test-owned user data directory (TS-§5). No fixed or configurable port exists, so parallel workers (R10.3) never collide and a scanner has no well-known target |
| SEC-9 Browser endpoint is a secret | The WebSocket URL contains a per-launch token path. It is kept in memory, never logged, never written to SQLite, artifacts, or reports, and masked in tracing output |
| SEC-10 No origin relaxation | Do not pass `--remote-allow-origins=*`. The engine is a non-browser client and connects without an `Origin` header; a page in the browser must not be able to open the socket. *(proposal; the Fase 0 spike confirms on current Chrome and Edge, R12.8)* |
| SEC-11 Dedicated profile | Default is a fresh temporary user data directory per run (R6.2), created with user-only permissions and deleted at run end. A persistent profile is opt-in and treated per section 7 |
| SEC-12 No leaked session | Every browser process noj-test launches is closed at run end, cancel, and app exit (R6.4); a Windows Job Object kills children if the engine dies (TS-§4). A leftover debug browser is a security defect as well as a resource leak (NFR-4) |
| SEC-13 Profile flags are reviewed | `flags` in a profile (domain model) can weaken the browser (`--disable-web-security`, `--load-extension`, `--remote-debugging-address`). The engine rejects the debugging flags above and warns on any flag from a deny-list *(proposal)*; flags from an untrusted workspace follow section 8 |
| SEC-14 One attach per target | The engine attaches with flattened sessions and keeps session ids internal; session ids are never exposed through IPC to the UI |

## 4. Recorder Bridge

The recorder injects a script with `Page.addScriptToEvaluateOnNewDocument` and receives events through `Runtime.addBinding` (D6, [ADR-0006](../architecture/adr/0006-recorder-by-injection.md)). The injected script and the binding live in the same JS world as the page, so page code can call the binding with any payload. Treat the channel like a public HTTP endpoint.

| Rule | Detail |
|---|---|
| SEC-15 Payload is data, never code | The engine deserializes each event with a strict serde type (unknown fields rejected, enum action names, bounded string lengths). Nothing in a payload is evaluated, used as a path, or used to pick a command |
| SEC-16 Size and rate caps | Per-event size limit, per-second event limit, and a maximum number of steps per draft *(proposal: values set in the E05 design)*. Excess events are dropped and counted; the recorder shows a "page is flooding the recorder" notice |
| SEC-17 Per-session binding name and nonce | The binding name and an event nonce are generated per recording session (random, not derivable). Events without the nonce are dropped. This stops accidental cross-talk and casual forgery; it does not stop a page that reads the injected script, so SEC-15 and SEC-16 remain the real defense |
| SEC-18 Minimal bridge authority | The only effect of a bridge event is to append a candidate step to the in-memory draft. The bridge cannot start runs, read variables, touch files, or call IPC |
| SEC-19 Isolated world where possible | Prefer a CDP isolated world for the injected code so page globals cannot overwrite recorder functions; fall back to the main world only where the spike (R12.8) shows isolated worlds cannot see the needed events *(proposal)* |
| SEC-20 Passwords never leave the page | The injected script reads no value from `input[type=password]`; it sends only a marker, and the engine writes a secret placeholder (R3.6). The engine also drops any event whose `type` field claims a non-password input but whose element is a password field |
| SEC-21 Text is text | Recorded element names, accessible names, and page text are untrusted strings. The UI renders them as text nodes only; `{@html}` and `innerHTML` are banned for any string that originated in a page (lint rule, section 12). Locator values are stored as data and are re-escaped when used in a selector or XPath expression |
| SEC-22 Draft before file | Recorder output is stored as a draft in SQLite and written to a test file only after the user confirms (R3.7), so a hostile page cannot write workspace files directly |

## 5. Tauri Host and Capabilities

`src-tauri` is a thin host (TS-§2). The WebView renders our own bundle only.

| Rule | Detail |
|---|---|
| SEC-23 Capability allowlist | Tauri 2 capability files list each command the UI needs by name and nothing else. New commands are added by changing a capability file in the same pull request as the command. Default-deny: no wildcard permission sets |
| SEC-24 No powerful plugins in the WebView | The shell, fs, http, and opener plugins are not granted to the WebView. File dialogs run in Rust commands and return workspace-validated paths; the UI never opens arbitrary files itself (TS-§2) |
| SEC-25 No remote content | Windows load the bundled UI only. No remote URL, no `iframe` to a remote origin, no CDN fonts or scripts. A strict CSP (`default-src 'self'`, no `unsafe-eval`, no inline script; exact string fixed in the E00 prototype) *(proposal)* |
| SEC-26 Commands validate their arguments | Every IPC command re-validates inputs in Rust: workspace paths per section 9, ids as ULIDs, enums as enums, sizes bounded. The UI is not a trusted caller even though it is our code (a WebView bug must not become a file-write primitive) |
| SEC-27 No secret values over IPC | Commands accept and return secret names only. Setting a secret sends the value once, UI to host to keyring, and the host drops it after the store call. Reads return a masked placeholder. Events forwarded to the UI pass through the masking filter first (section 6) |
| SEC-28 Navigation lock | The main WebView cannot navigate away from the bundled origin; link clicks in rendered text (error messages, report preview) open in the OS default browser through a Rust command that accepts `http` and `https` only |
| SEC-29 Release hardening | DevTools disabled in release builds, asset protocol and unneeded Tauri features off, so a larger feature set does not bring a larger attack surface (also supports R12.1) |
| SEC-30 CLI has no IPC | `noj-cli` links no Tauri crate (R11.4), so SEC-23 to SEC-29 do not apply to it; its own boundary is argv, environment, and the workspace files (sections 6 and 9) |

## 6. Secrets

Secrets are variables marked secret (R7.5). Storage is the OS credential store through the `keyring` crate (TS-§9). Ships in Fase 1B.

| Rule | Detail |
|---|---|
| SEC-31 Where a secret may live | OS credential store, process memory while a run needs it, and `NOJ_TEST_SECRET_<NAME>` environment variables for the CLI when the store is unavailable (R11.5). Nowhere else |
| SEC-32 Where a secret must not live | Workspace files, SQLite, artifacts, logs, reports, clipboard history created by noj-test, crash dumps, and Git. Environment files hold secret names only (domain model, Environment) (R1.6, R18.13) |
| SEC-33 Naming | Credential entry key is `noj-test/<workspace id>/<environment>/<name>` *(proposal, domain model)*. See Q-01 for the clone-collision case |
| SEC-34 Masking is one filter | `noj-engine` owns a single masking filter applied to logs, step results, error text, DOM snippets, console and network capture, artifact text, and report content before they leave the engine (TS-§9, R9.6). No output path may bypass it; the sinks for `tracing`, SQLite writes, report writers, and IPC events all take already-masked values |
| SEC-35 What the filter matches | Exact value of each secret resolved in the run, plus its URL-encoded, JSON-escaped, and Base64 forms *(proposal)*. Replacement is a fixed mask (`******`), never a length-preserving one |
| SEC-36 Short values | Secrets shorter than a minimum length *(proposal: 4)* are rejected at save time because masking them would corrupt unrelated text |
| SEC-37 Typed secrets | A step that types `{{secret}}` into a field records only the placeholder. Echo of the value in page text is caught by SEC-34 when the run captures it; the browser itself masks password inputs |
| SEC-38 Screenshots | A screenshot is raw pixels and cannot be masked after capture. The run view and the report warn that screenshots can show page-rendered secrets; the report setting "failures only" (R9.8) is the default. A step flag to suppress the screenshot is an E07 design option |
| SEC-39 CLI environment | `NOJ_TEST_SECRET_*` values are read once at start and removed from the engine's own copy of the environment passed to child processes (the browser must not inherit them) |
| SEC-40 Memory | Secret values are held in a zeroize-on-drop wrapper type with no `Debug` or `Display` output, so a stray `{:?}` cannot print them |
| SEC-41 Logs of resolution failures | A failed placeholder reports the variable name only, never its value (R7.7) |

Authoring aids that read the page (element picker, locator tester, R4.5, R15.3) show element attributes. They apply the same filter and never show the `value` of a password field.

## 7. Saved Login State and Persistent Profiles

A saved browser storage state (cookies and local storage, R18.7) is a bearer credential: anyone holding it is logged in. It is a secret by definition.

| Rule | Detail |
|---|---|
| SEC-42 Location | Per-run temp folder under the OS per-user temp directory, created with user-only permissions, never under the workspace and never under `.noj-test/` (R18.7, TS-§9) |
| SEC-43 Lifetime | Deleted when the suite ends, on cancel, and on stale-run cleanup at next start (domain model, results are append-only but the state file is not a result). Never reused across suites or app restarts |
| SEC-44 Never indexed or exported | The artifact index (R9.1) holds no row for it. Reports, JSON, JUnit, and zip export (R13.4) exclude it. The masking filter treats cookie values in it as secrets |
| SEC-45 No manual copy path | The UI offers no "export login state" action in v1 *(proposal)*. Reusing state means re-running the login test (R18.7) |
| SEC-46 Persistent profile | An opt-in `userDataDir` (R6.2) holds cookies and history of a real session. It is flagged non-portable and secret-bearing; the editor warns if the directory is inside the workspace folder, because Git would pick it up |
| SEC-47 Rate limit interplay | Reusing state is also the control that keeps logins under the environment limit (R18.8); a lockout is a denial-of-service on the tested account, so the pre-run warning is a safety rule and not only convenience |

## 8. Script Sandbox and Restricted Mode

Scripts are the only place a workspace file carries code (D4, R14, Fase 4). A cloned repository is therefore a code-execution request.

### Sandbox (R14.1 to R14.3)

| Rule | Detail |
|---|---|
| SEC-48 Engine | `rquickjs` (QuickJS) in `noj-engine`, behind a Cargo feature so earlier installers carry no JS engine (TS-§8) |
| SEC-49 Capabilities | Only the noj-test API: `page.evaluate`, variable get and set, logging, assertions (R14.2). No `fs`, `net`, `process`, `os`, module loader, `eval` of host strings, or timers that outlive the step |
| SEC-50 Limits | Memory limit, stack limit, and an interrupt handler for the time limit (R14.3). Exceeding any fails the step with a clear error and releases the runtime |
| SEC-51 One runtime per step | A fresh context per script step; no state leaks between steps except through the declared variable API |
| SEC-52 `page.evaluate` is page-side | It runs in the untrusted page. Arguments are serialized data; the return value is size-capped, treated as untrusted data, and passed through the masking filter. A script gets no handle to the CDP session |
| SEC-53 Variable access | A script can read a secret variable only if the step declares it; read values enter the masking filter set for the run |

### Restricted mode (R14.4)

| Rule | Detail |
|---|---|
| SEC-54 Trigger | A workspace that contains a `script` step opens in restricted mode on first open until the user trusts it (R14.4). Restricted mode disables script execution; the user can still read, edit, and run non-script tests |
| SEC-55 Trust record | Trust is stored in the app data folder, not in the workspace (a file in the repo could grant itself trust), keyed by the canonical workspace path *(proposal)*. Trust is dropped when a file containing a script changes outside the app (R1.5 detection), so a later `git pull` cannot add code silently |
| SEC-56 Visible | Script steps show an icon in the editor and appear in the report (R14.5); the trust prompt lists the script steps and where they are |
| SEC-57 CLI | The CLI has no prompt. It refuses to run script steps unless an explicit opt-in flag is given *(proposal, E10 and E13 fix the flag name)*; refusal exits with code 2 (R11.3) |
| SEC-58 Beyond scripts | Profile `flags`, `proxy`, and `userDataDir` from an untrusted workspace are also launch-time risks (section 3, SEC-13). R14.4 names scripts only; extending restricted mode to these is Q-02 |

## 9. Path Traversal and File Access

Every path that reaches the file system comes from a workspace file, a data file, a zip entry, a page, or an IPC argument. None is trusted.

| Rule | Detail |
|---|---|
| SEC-59 One path type | `noj-store` exposes a `WorkspacePath` that can only be built by resolving a relative path against the workspace root; all store functions take it, none take `&str` or `PathBuf` |
| SEC-60 Resolution | Reject absolute paths, drive letters, UNC (`\\server\share`), `..` components, empty and NUL-containing names, and on Windows reserved device names (`CON`, `NUL`, `COM1`...) and alternate data streams (`name:stream`). Then canonicalize and require the result to start with the canonical workspace root |
| SEC-61 Links | Symlinks and Windows junctions that resolve outside the root are rejected when listing, reading, or writing. The directory scan does not follow links out of the root *(proposal)* |
| SEC-62 Names we generate | Test, element, and suite file names come from user input and are validated against a conservative character set and length; artifact paths use ULIDs we generate and never any page-supplied string |
| SEC-63 Cross-file references | `runTest` callee, element `ref`, suite `tests`, `setup`, and `teardown` entries, and data-file names (domain model) resolve through SEC-59 and SEC-60. A reference that does not resolve inside its expected folder is a validation error (R2.5) and a failure before acting at run time (R7.7) |
| SEC-64 Atomic write and rename | Temp file is created in the target folder (R1.3), never in a shared temp dir, so a rename cannot cross the root; the temp name is not user-controlled |
| SEC-65 `uploadFile` | Relative paths resolve under the workspace `data/` folder through SEC-59. An absolute path is allowed only when the user typed it in the GUI, is marked in the editor, and is refused in restricted mode and by the CLI unless opted in *(proposal)* |
| SEC-66 Downloads | Saved to the per-run temp folder (R18.6). The file name is the suggested name reduced to its base name, stripped of path separators and reserved names, and prefixed with a counter if it collides; assertions read only from that folder |
| SEC-67 Zip import | Zip import (R13.4) rejects entries that fail SEC-60 (zip slip), caps total uncompressed size, entry count, and compression ratio *(proposal)*, never overwrites existing files without confirmation (R13.5), and never extracts `.noj-test/` content |
| SEC-68 Zip export | Export includes workspace files only and excludes `.noj-test/`, so no database, artifact, or login state leaves with it (SEC-44) |
| SEC-69 Importers | `.side` and Katalon importers (R13.1, R13.2) treat input as untrusted text: bounded size, no entity expansion if XML is parsed, and every unmapped item is listed rather than dropped |
| SEC-70 File watcher | Change events from `notify` are mapped back through SEC-59; an event for a path outside the root is ignored |

## 10. Secret Masking in Reports and Exports

Reports are the artifact most likely to be shared (R9.5, R9.6).

| Rule | Detail |
|---|---|
| SEC-71 Mask at write | HTML, JUnit XML, and JSON are generated from already-masked step results (SEC-34). A report writer never reads a raw secret, so a bug in a writer cannot leak one |
| SEC-72 Same filter for all formats | One masking implementation covers HTML, JUnit, JSON, console output, and `--verbose` CLI lines (R11.6) |
| SEC-73 Escape page-derived text | Error text, DOM snippets, console and network messages, and step values are HTML-escaped in the HTML report and XML-escaped in JUnit. The report embeds no remote resource and no page-derived script, so it opens offline and inert (R9.5) |
| SEC-74 Report CSP | The HTML report carries a restrictive `Content-Security-Policy` meta (no remote sources, no inline event handlers); its own small script, if any, is part of the embedded template and not built from run data *(proposal)* |
| SEC-75 URLs | Query strings and fragments of navigated and failed-request URLs are recorded with values of parameters named like `token`, `key`, `password`, `session`, `auth`, and `code` masked *(proposal: list set in E07)*; the `Authorization` header and `Cookie` values are never captured |
| SEC-76 Console and network capture | Failure evidence (R5.3) keeps method, URL (masked per SEC-75), status, and error text; request and response bodies are not captured by default |
| SEC-77 Metadata | Reports record app version, browser version, environment name, and time (R9.6). They do not record the user name, machine name, absolute workspace path, or temp paths *(proposal)* |
| SEC-78 Screenshots in reports | See SEC-38; the report states in its header when screenshots are included |
| SEC-79 Verification | A test runs a fixture with a known secret through every format and asserts the value, and its encoded forms, appear nowhere in the output bytes |

## 11. Captcha Policy

Binding decision: noj-test does not solve, bypass, or evade captchas or bot detection (D12, R18.10). This is a permanent non-goal, not a deferred feature.

| Rule | Detail |
|---|---|
| SEC-80 No solving | No captcha-solving service, no OCR or model for challenges, no token forging, no replay of challenge responses |
| SEC-81 No evasion | No stealth mode, fingerprint spoofing, automation-flag hiding, or behavior emulation whose purpose is to defeat bot detection. A profile may set a user agent or locale for testing a site, but not as an evasion feature |
| SEC-82 Supported routes | The three routes of R18.10, documented in the user guide: (1) reuse a saved login state (R18.7, section 7); (2) run against an environment where the team configured the captcha test key or disabled the check (OP-8); (3) pause at a "manual step" for a human to solve it, then continue |
| SEC-83 Manual step | The run pauses on the step, the browser window is visible and focused, the run view shows what to do, and the engine resumes only on the user's explicit action. The pause has a timeout; on timeout the run ends `errored` with reason, never loops (R5.7) |
| SEC-84 Headless | A manual step in a headless profile is a validation error at save time and a pre-run error in the CLI (exit code 2, R11.3), because no human can act |
| SEC-85 Detection, not defeat | The engine may detect a known captcha frame and stop with a clear message that names the three routes. It does not retry in a loop, since repeated failed challenges trigger lockouts on the target account |
| SEC-86 Review gate | Any change that adds a capability named in SEC-80 or SEC-81 is rejected in review, even if optional or off by default |

Scope note: this applies to the reference CRM Portal and to any site. The tested sites' own policies (rate limits, terms of use) remain the user's responsibility; noj-test supplies the warning of R18.8 but no override.

## 12. Verification

Each rule has a check that fails if the rule breaks. The test epics own the code; this table fixes what they must prove.

| Rule | Check | Where |
|---|---|---|
| SEC-7, SEC-8, SEC-10 | Spike and integration test: launched browser listens on loopback only, port differs per launch, no `--remote-allow-origins` in the command line | noj-driver (E03, E04) |
| SEC-12 | Kill the engine mid-run on Windows; no browser child remains | noj-driver |
| SEC-15, SEC-16 | Fuzz and property tests on the bridge decoder: oversized, malformed, and flooding events never panic and never reach the draft past the caps | noj-engine recorder (E05) |
| SEC-20 | Fixture page with a password field: no keystroke value appears in any draft step | E05 |
| SEC-21 | Lint rule fails the UI build on `{@html}` or `innerHTML` fed by page-derived data | /ui |
| SEC-23, SEC-24 | CI check diffs the capability files; a new command or plugin permission requires a security-tagged reviewer | src-tauri |
| SEC-27 | Test: no IPC command or event payload contains a secret value | src-tauri |
| SEC-34, SEC-79 | Golden test across HTML, JUnit, JSON, logs, and CLI output with a known secret and its encoded forms | noj-engine (E07, E08) |
| SEC-42 to SEC-44 | Test: login state file path is outside the workspace and `.noj-test/`, is absent from the artifact index, and is gone after run end and cancel | E09, E15 |
| SEC-54, SEC-55 | Test: workspace with a script step opens restricted; a changed script file drops trust | E13 |
| SEC-59 to SEC-61 | Property tests over hostile paths (`..\`, `/etc`, `C:\`, `\\host\x`, `NUL`, `a:b`, links out of the root) on every store entry point | noj-store (E01) |
| SEC-67 | Zip-slip fixture: no file is written outside the target | E11 |
| SEC-80, SEC-81 | Review gate; the dependency list is checked for captcha or stealth libraries | PR template |

Dependencies and releases: `cargo deny` for advisories and licenses, `npm audit` for the UI tree (TS-§10), pinned lockfiles with `--locked` and `npm ci` (TS-§13).

## 13. Workspace Trust Beyond Scripts

A shared workspace is data written by someone else. Without scripts, the remaining danger is that a test sends a secret where the author wants it.

| Case | Rule |
|---|---|
| Secret to an unexpected host | A hostile test can `navigate` to an attacker URL and `type` `{{password}}`. Controls: secrets resolve only from the credential store entry bound to the workspace id and environment (SEC-33); the first run in a workspace the app has not seen shows the base URLs of the active environment and the steps that type secret variables *(proposal, see Q-01 and Q-02)*; the CLI is meant for trusted CI checkouts and does not prompt |
| Cloned workspace id | The workspace `id` survives a clone (domain model), so a clone on the same machine resolves the original's keyring entries. This is intended for a team using the same machine account, but is a leak path for a hostile clone (Q-01) |
| External paths | `userDataDir` and absolute upload paths are visible in the first-run summary and are subject to SEC-46 and SEC-65 |

## 14. Distribution and Update Security

| Rule | Detail |
|---|---|
| SEC-87 Signing | Authenticode on Windows, notarization on macOS (R17.2, TS-§2); the CI signing key is not available to pull-request builds |
| SEC-88 SBOM | One SBOM per release covering Cargo and npm trees (R17.2); a release is blocked if `cargo deny` or `npm audit` reports an unwaived high-severity advisory |
| SEC-89 Updates | Off by default and opt-in (R17.3). An update never installs without confirmation, is verified by signature before install, and comes over HTTPS. A failed signature leaves the installed version untouched |
| SEC-90 No telemetry | No analytics, crash upload, or update ping unless the user triggers it (D8, R17.4). Crash logs stay local and pass the masking filter (SEC-34) |
| SEC-91 Per-user install | No admin rights (R17.1), so noj-test never needs elevated privileges and never runs a browser elevated |

## 15. Open Questions

| ID | Question | Owner |
|---|---|---|
| Q-01 | Should the credential store key include a per-machine workspace trust token so a cloned workspace with the same `id` cannot read the original's secrets, or is same-id sharing required for team use on one machine | E08 |
| Q-02 | Should restricted mode (R14.4) also cover profile `flags`, `proxy`, an external `userDataDir`, and the first run of an unseen workspace, or stay limited to scripts. R14.4 names scripts only | E01, E13 |
| Q-03 | Is the browser debug endpoint on Windows reachable by another local user on a shared machine; the Fase 0 spike measures it with the temporary profile and records the answer in the R12.8 sign-off | E00, E04 |
| Q-04 | Are isolated-world injected scripts able to observe all events the recorder needs on both Chrome and Edge (SEC-19) | E00, E05 |
| Q-05 | Which parameter-name list and header handling does the URL masking of SEC-75 need for the reference apps, once OP-7 provides accounts | E07, E15 |
