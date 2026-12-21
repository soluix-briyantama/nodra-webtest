# UI Guidelines

Layout, flows, and accessibility rules for the Svelte UI in `/ui` (hosted by `src-tauri`). Requirement criteria are cited by token only; see [requirements.md](../product/requirements.md). Scope context: [project-overview.md](../product/project-overview.md). Bindings, sizes, and times marked *(proposal)* are validated in usability checks before design freeze; they are not frozen.

## 1. Workspace layout

```mermaid
flowchart LR
  S[Sidebar<br/>Tests · Elements · Suites · Environments · Data · History]
  subgraph Main[Main area]
    TB[Toolbar<br/>environment · profile · Record · Run · Stop]
    ED[Editor<br/>step table + step detail]
  end
  SP[Side panel<br/>Console · Network · URL · Locator tester]
  S --- Main
  Main --- SP
```

| Area | Guidance |
|---|---|
| Sidebar | Tree of workspace files by kind; unsaved marker as text plus icon; collapsible to icons; recent workspaces on the welcome screen only (R1.2) |
| Toolbar | Environment selector (R7.3), profile selector (R6.3), Record, Run, Stop; Run state always visible (idle, running, paused, finished) |
| Step table | One row per step: action, target, value, options (R2.1); inline edit; validation marker with text (R2.5); disabled steps struck through and labelled "Disabled" |
| Step detail | Below or beside the table: full target locator list with match counts, step timeout, soft-fail, notes |
| Side panel | Console, network failures, current URL of the controlled page during a run (R15.4); locator tester (R15.3); hidden when idle |
| Result strip | Per-step status icon plus label, duration, healed marker; selecting a failed step shows screenshot and error (R5.3, R9.2) |
| Panels | Resizable; sizes remembered locally in the workspace's `.noj-test/` folder, never in test files |
| Window | Minimum 960 x 600 logical (CSS) px; three columns from 1200 px, side panel below the main area from 960 to 1199 px; rules below |

Window and reflow:

- Minimum window is 960 x 600 logical (CSS) px, enforced by the host window (`src-tauri` window config `minWidth` 960, `minHeight` 600). Windows display scaling of 100-200% does not change the logical minimum.
- At >= 1200 px: sidebar, main area, and side panel in three columns.
- At 960-1199 px: the side panel moves below the main area with its own scroll; the sidebar stays.
- No horizontal scroll in core flows at the minimum window size. The sidebar may collapse to an icon rail.
- Fixed chrome sizes live in tokens (`--sidebar-w`, `--inspector-w`, `--topbar-h`, `--statusbar-h`, section 10), not in this text beyond the breakpoints.
- Persistent top bar: a `Help` control sits in the same top-bar position on every screen, including Welcome, immediately before the theme toggle at the far right. It opens the shortcut reference and the documentation link (WCAG 2.2 SC 3.2.6).

Principles:

- Task first: the step table owns the width; chrome stays small (R12.2, R12.5).
- Every state is shown in text and icon, never in color alone.
- The controlled browser is a separate window. The app never embeds it; focus moves between the two predictably (section 3.4).
- Empty states say what the area is for and give one primary action (section 7).
- No modal for anything that can be inline; modals only for confirm of destructive or file-changing actions (R4.6, R16.2).
- Animations only to communicate state; honor reduced motion.

## 2. Component standards

| Component | Standard |
|---|---|
| Step table | `role=grid`; roving tabindex; arrow keys move cell, `Enter` edits, `Esc` cancels edit, `F2` edits; virtualized above 200 rows while exposing `aria-rowcount`, `aria-rowindex`; keystroke p95 < 100 ms at 1,000 steps (R12.5). ARIA contract below the table |
| Step row actions | Move up, move down, duplicate, disable, delete as buttons and menu items; drag handle is optional extra, never the only path (R2.3, R2.4) |
| Locator list | Ordered list with rank number, kind, value, match count, flags (ambiguous, fragile); reorder by move buttons (R4.4, R4.5, R4.7) |
| Status badge | Icon + text: Passed, Failed, Healed, Skipped, Errored, Running, Paused, Disabled; tabular numerals for duration. Icons below the table |
| Dialog | Focus trapped, focus returns to trigger, `Esc` cancels, primary button named by verb (`Save test`, `Promote locator`), never `OK` |
| Toast | `role=status`; errors that need action use `role=alert`, persist, have a dismiss control; never the only place an error appears |
| Command palette | `Ctrl+K` *(proposal)*; lists actions with their bindings |
| Banner | Inline, above the editor: read-only file (R1.4), external change (R1.5), restricted mode (R14.4); has an action button and no auto-dismiss |
| Destructive action | Names consequence and count: `Delete element "login-button"? Used in 4 steps.` (R4.6); undo where feasible (R2.3) |

Status icons (the text label is the contract; the drawings may change in `/ui`, the meaning may not). Icons are vector (CSS-mask SVG), never text glyphs, so they render the same on every OS font set:

| Status | Icon (`.ic-*`) | Shape |
|---|---|---|
| Passed | `check` | tick |
| Failed | `x` | cross |
| Healed | `half` | half-filled circle |
| Skipped | `circle` | empty circle |
| Errored | `alert` | triangle with mark |
| Running | `circle-dashed` | dashed circle (rotates only when motion is allowed) |
| Paused | `pause` | two bars |
| Disabled | `ban` | circle with slash |

Step table ARIA contract:

- `role=grid`; `aria-rowcount` counts the header row (rows + 1); every row has `aria-rowindex`, the header row is 1.
- Roving tabindex on cells: exactly one cell has `tabindex=0`; rows are not tab stops.
- The selected row has `aria-selected=true`.
- The focus ring is never clipped by the table edge.

## 3. Core flows

### 3.1 First run in 5 minutes

Goal: from first launch to a green recorded test in <= 5 minutes, with no setup beyond having Chrome or Edge (overview objective; R6.1, R6.6, R3, R5). Time marks are budget targets *(proposal)* checked in usability sessions.

```mermaid
flowchart LR
  A[Launch] --> B[Welcome: browser check]
  B --> C[Create workspace: pick folder]
  C --> D[Record: enter URL]
  D --> E[Click through site]
  E --> F[Stop and name test]
  F --> G[Run]
  G --> H[Green result]
```

| Step | Screen | Budget | Rule |
|---|---|---|---|
| 1 | Welcome | 0:20 | Shows detected browsers (Chrome, Edge) with versions and a default pick (R6.1). If none found: message and install link, nothing is downloaded (R6.6, D1). Buttons: `Create workspace`, `Open workspace` |
| 2 | Create workspace | 0:40 | Folder picker with a suggested path; creates the structure of R1.1; name defaults to the folder name; one field, one button |
| 3 | Empty workspace | 0:10 | One primary action: `Record a test`. Secondary: `New empty test` |
| 4 | Record start | 0:20 | One field: start URL. Profile defaults to temporary profile, headed (R6.2). Button `Start recording` |
| 5 | Recording | 1:30 | Browser window opens; app shows live step list (R3.5); a banner states `Recording. Click through your site. Stop here when done.` |
| 6 | Stop and name | 0:30 | Draft is already saved to SQLite (R3.7); dialog asks name and confirms; test file is written only on `Save test` |
| 7 | Run | 0:30 | `Run` is focused after save; steps light up as they pass (R5.1, R5.2) |
| 8 | Result | 0:10 | `All steps passed` plus the single next action `Add an assertion` (R8.1) |

Rules:

- No tour, no wizard longer than the steps above, no account, no telemetry prompt (D8).
- A password field typed during recording shows `Password not recorded. Placeholder {{password}} added. Bind it to a secret` as an inline prompt with a `Bind secret` action (R3.6, R7.5); the first-run path works without it on sites with no login.
- Phase note: steps 4-6 need the recorder (Fase 1B). In Fase 1A the empty workspace offers `New empty test` as primary.

### 3.2 Record

Entry: toolbar `Record` or `Ctrl+Shift+R` *(proposal)* (R3.1).

1. Dialog: profile, start URL, `Start recording`.
2. Browser launches; the app switches the main area to the recorder view: live step list on the left, selected step detail on the right.
3. Controls: `Pause`, `Resume`, `Undo last step`, `Stop` (R3.5). The state (Recording, Paused) is text in the toolbar and announced politely.
4. Inserting an assertion: right-click an element in the browser, choose `Assert` and one of text, visible, value, enabled, count (R3.5). Keyboard path in the app: select the step, `Ctrl+Shift+A` adds an assertion step against the same element *(proposal)*.
5. Typing is coalesced into one `type` step per field (R3.2); the step list updates the existing row instead of adding rows.
6. Each recorded step shows its primary locator and rank kind. A step whose best locator is CSS or XPath carries the label `Fragile locator` (R4.7); the user can open the locator list without leaving the recorder (R4.5).
7. Stop: draft saved to SQLite; dialog names the test and confirms file write (R3.7). Close without saving keeps the draft in a `Drafts` list in the sidebar.

Widget-aware recording is described in section 8.

### 3.3 Fix a failed step

Entry: run ends or pauses with a failed step (R5.3, R15.5).

```mermaid
flowchart LR
  A[Step fails] --> B[Run pauses on failure]
  B --> C[Evidence: screenshot, DOM snippet, console, network]
  C --> D[Highlight element in browser]
  D --> E[Edit step or locator]
  E --> F[Try this step]
  F -->|passes| G[Resume from this step]
  F -->|fails| E
```

| Stage | UI behavior |
|---|---|
| Fail | The failed row is selected; focus moves to the error summary with `role=alert`: `Step 7 failed: "Save" button not found within 10 s (ELEMENT_NOT_FOUND). 2 of 3 locators matched nothing.` |
| Evidence | Tabs in the detail area: Screenshot, Page (URL, DOM snippet of the target), Console, Network, Locators tried with outcome each (R5.3, R5.1) |
| Locate | `Highlight in browser` highlights the resolved element, or says `No element resolved` (R15.1); the locator tester takes any locator and shows count and highlight (R15.3) |
| Edit | Edit value, timeout, or the locator list in place; `Pick element` opens the live picker (R4.5) |
| Verify | `Try this step` (`Ctrl+Enter`) runs only that step against the open session (R15.2) |
| Continue | `Resume from here` continues without restarting the test (R15.5); `Stop` ends the browser within 2 s (R5.4) |
| Save | Edits made while paused are applied to the run in memory immediately; the file changes only on save, and the dirty marker says so |

If the run was not paused (finished with failures), the same actions exist as `Open session at this step`, which launches the profile, replays up to the previous step, and pauses there.

### 3.4 Healing review

Phase: Fase 3 (R16). Entry: after a run, the result strip shows `3 steps healed` as a link; also reachable from the sidebar `History` and from the unstable-elements list (R16.4).

1. A healed step ran and passed with a lower-ranked locator (R16.1). The review screen lists each healed step: element, failed primary locator, working fallback, match count, run count it happened in.
2. Actions per item: `Promote locator` (fallback becomes primary; file changes only now, R16.2), `Keep as is`, `Open step`. Nothing is selected by default.
3. When all locators failed, the item is a failed step with suggested candidates (same role and name, same text, nearby test id) with a confidence score and the reason each was suggested (R16.3). Candidates are never applied automatically; the user chooses `Use candidate`, which writes the locator and then offers `Try this step`.
4. A diff preview shows the element file change before it is written; `Save` writes atomically (R1.3).
5. `Promote all healed` applies to fallbacks that already passed in a run, shows the count in a confirm dialog, and never includes similarity candidates.
6. Unstable elements list: element, success rate, last failure, uses (R16.4). Sort by success rate ascending.

Copy rule: a healed step is shown as `Healed`, never as plain `Passed`, in every list and report so the engineer is not given false comfort.

## 4. Screen sketches

### 4.1 Test editor

```text
+------------------------------------------------------------------------------+
| noj-test  [staging v] [Edge temp profile v]   [o Record] [> Run] [# Stop]    |
+-----------+------------------------------------------------------+-----------+
| Tests     | login-and-open-grid                    tags: smoke    | Console   |
|  login    |  # Action        Target             Value    Opts     | (hidden   |
|  grid-    | -- ------------- ------------------ -------- ------   |  until a  |
|  search * | 1  navigate      -                  {{baseUrl}}       |  run      |
| Elements  | 2  type          Username field     admin             |  starts)  |
|  login    | 3  type          Password field     {{password}} (s)  |           |
| Suites    | 4  click         Sign in button                       |           |
| Env       | 5! wait for      Menu "Sales"       {{menuWait}}      |           |
| Data      | 6  click         Menu "Sales"                         |           |
| History   | [+ Add step]  [Duplicate] [Move up] [Move down] [Disable]|           |
+-----------+------------------------------------------------------+-----------+
| Step 4 selected. Locators (3). Step 5: Unknown variable {{menuWait}}.        |
|  1 role+name  button "Sign in"           1 match                             |
|  2 text       "Sign in"                  2 matches  Ambiguous                |
|  3 css        .btn.btn-primary           1 match    Fragile locator          |
+------------------------------------------------------------------------------+
```

Legend: `*` unsaved, `!` validation marker (always with text in the status line), `(s)` secret value masked. Sketch is layout only; copy follows section 6.

### 4.2 Run view, paused on a failed step

```text
+------------------------------------------------------------------------------+
| Run: login-and-open-grid   Paused on failure   [Resume] [Step over] [Stop]   |
+-----------------------------------------+------------------------------------+
| Steps                                   | Step 6 FAILED  10.2 s              |
| [ok]  1 navigate           0.8 s        | "Save" button not found within     |
| [ok]  2 type               0.1 s        | 10 s (ELEMENT_NOT_FOUND)           |
| [ok]  3 type               0.1 s        | Tabs: Screenshot | Page | Console  |
| [ok]  4 click              0.3 s        |       | Network | Locators tried   |
| [hl]  5 click   Healed     0.4 s        | +--------------------------------+ |
| [X]   6 click              10.2 s       | | (screenshot at failure)        | |
| [ - ] 7 assert             not run      | +--------------------------------+ |
|                                         | URL https://app.test/orders/new    |
| Console: 2 errors  Network: 1 failed    | [Highlight in browser] [Try step]  |
+-----------------------------------------+ [Edit locators]  [Resume from here]|
                                          +------------------------------------+
```

Legend: `[ok]` Passed, `[hl]` Healed, `[X]` Failed, `[ - ]` Skipped; the real UI uses icons with these text labels.

### 4.3 Healing review (Fase 3)

```text
+------------------------------------------------------------------------------+
| Healing review: run 2026-12-15 10:42      3 healed   1 needs a locator       |
+------------------------------------------------------------------------------+
| Healed (fallback passed)                                                     |
|  Element "Save button"     in 4 steps     seen in 3 of last 5 runs           |
|    primary  testid  [data-testid=save]      no match                         |
|    working  role    button "Save"           1 match                          |
|    [Promote locator]  [Keep as is]  [Open step]                              |
|                                                                              |
| Needs a locator (all failed)                                                 |
|  Element "Export link"                                                       |
|    Candidate 1  text "Export"       confidence 0.82  same text, same role    |
|    Candidate 2  css  a.export-btn   confidence 0.41  nearby test id          |
|    [Use candidate 1]  [Use candidate 2]  [Open step]                         |
+------------------------------------------------------------------------------+
| Files change only when you choose Promote or Use. [Promote all healed (3)]   |
+------------------------------------------------------------------------------+
```

## 5. Keyboard map

Every function reachable by mouse is reachable by keyboard. Bindings are proposals *(proposal)*; `Ctrl` is `Cmd` on macOS. A searchable shortcut reference opens from the palette (`Ctrl+K`, then `Keyboard shortcuts`) and from the Help menu.

| Context | Action | Binding |
|---|---|---|
| Global | Command palette | `Ctrl+K` |
| Global | Open workspace / new test / save | `Ctrl+O` / `Ctrl+N` / `Ctrl+S` |
| Global | Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` |
| Global | Move focus between sidebar, editor, side panel | `F6` / `Shift+F6` |
| Global | Focus the controlled browser window | `Ctrl+Alt+B` |
| Run | Run all, or resume when paused | `F5` |
| Run | Run selected steps | `Ctrl+Shift+Enter` |
| Run | Run from here | `Ctrl+F5` |
| Run | Pause | `Ctrl+Shift+F5` |
| Run | Step over | `F10` |
| Run | Stop | `Shift+F5` |
| Run | Try this step | `Ctrl+Enter` |
| Record | Start recording | `Ctrl+Shift+R` |
| Record | Pause or resume recording | `Ctrl+Shift+P` |
| Record | Undo last recorded step | `Ctrl+Backspace` |
| Record | Stop recording | `Shift+F5` |
| Step table | Move cell | Arrow keys; `Home` / `End` row start and end |
| Step table | Edit cell / cancel edit | `Enter` or `F2` / `Esc` |
| Step table | Add step below | `Insert` |
| Step table | Duplicate step | `Ctrl+D` |
| Step table | Disable or enable step | `Ctrl+Shift+D` |
| Step table | Delete step | `Delete` |
| Step table | Move step up / down (non-drag, R2.4) | `Alt+Up` / `Alt+Down` |
| Step table | Select range / all | `Shift+Arrow` / `Ctrl+A` |
| Locator list | Move locator up / down | `Alt+Up` / `Alt+Down` |
| Locator list | Open picker for this element | `Ctrl+Shift+E` |
| Result | Next / previous failed step | `F8` / `Shift+F8` |
| Healing review | Promote locator / keep as is | `Enter` / `K` |
| Dialogs | Confirm / cancel | `Enter` / `Esc` |

Rules:

- Shortcuts appear in tooltips and menus; none relies on a letter key alone outside a focused list.
- No binding depends on hover; hover content is reachable by focus.
- Browser-window shortcuts are never intercepted: the app does not capture keys while the controlled browser has focus, except through the recorder's own capture of page input.
- Rebinding is out of scope for the first release; the table is the single source in code so it can be exposed later.

## 6. Voice and microcopy

Direct, specific, never promotional. Sentence case. One name per concept: Test, Step, Element, Locator, Suite, Run, Profile, Healed (Glossary in requirements).

| Situation | Copy |
|---|---|
| Primary actions | `Record`, `Run`, `Stop`, `Save test`, `Try this step`, `Resume from here` |
| Run passed | `All steps passed` |
| Run failed | `Test failed at step 6` |
| Run errored | `Run errored: browser did not respond (BROWSER_TIMEOUT)` |
| Healed | `Healed: used fallback locator role "Save"` |
| Fragile locator | `Fragile locator: index-based XPath` |
| Ambiguous locator | `Ambiguous: matches 3 elements` |
| Fixed wait | `Fixed wait. Prefer waiting for an element or URL` |
| Unknown variable | `Unknown variable {{baseUrl}}. Define it in the environment` |
| No browser | `No Chrome or Edge found. Install one, then reopen noj-test` |
| Newer file | `Opened read-only: this file was saved by a newer noj-test (schema 3)` |
| External change | `File changed on disk. Reload or keep your edits` |
| Secret field | `Password not recorded. Placeholder {{password}} added. Bind it to a secret`; action `Bind secret` (R3.6, R7.5) |
| Disabled step | Badge label `Disabled`, step text struck through |
| Help control | `Help` |
| Captcha pause | `Waiting for you to solve the captcha in the browser, then press Resume` |
| Rate limit | `This suite would exceed 10 logins per 60 s. Reduce workers or reuse login state` |
| Worker cap | `Using 2 workers instead of 4: not enough free memory for more` |

Error template: `<Operation> failed: <cause> (<CODE>). <Next step>.` Example: `Run errored: Chrome exited during step 3 (BROWSER_EXITED). Check the profile flags, then run again.` Never `Something went wrong` when a cause is known. Error codes map to messages in one place in `noj-core`; details (masked of secrets, R7.5, R9.6) sit behind a `Details` disclosure. Secrets never appear in copy, tooltips, or toasts.

## 7. Empty states

One sentence on what the area is for, plus one primary action.

| Area | Sentence | Action |
|---|---|---|
| Welcome, no workspace | `A workspace is a folder that holds your tests.` | `Create workspace` |
| No tests | `No tests yet. Record one or build steps by hand.` | `Record a test` |
| Empty test | `This test has no steps.` | `Add step` |
| No elements | `Elements are named targets shared by tests. They appear when you record or pick one.` | `Pick an element` |
| No suites | `A suite runs several tests together.` | `New suite` |
| No environments | `Environments hold values like the base URL per system.` | `New environment` |
| No data files | `Data files run one test once per row.` | `Add data file` |
| No history | `No runs yet. Run a test to see its result here.` | `Run a test` |
| No browser | `No Chrome or Edge found.` | `Open install page` |
| Healing review empty | `Nothing healed in this run.` | none |
| Side panel idle | `Console and network show here while a test runs.` | none |
| Recorder, no steps yet | `Waiting for your first click in the browser.` | `Stop` |

## 8. Widget-aware recording UX (ag-grid and date pickers)

Applies R18.3, R18.4, R18.5 (Fase 1B); widget adapter logic lives in E16.

### 8.1 Detection feedback

- When the recorder detects a widget it adds a labelled chip to the step row, for example `ag-grid`, `Date picker`, `Overlay`, so the engineer sees why a step looks different.
- Chips are text with icon; they are not required to understand the step.
- Every widget-aware step has a `Record as plain clicks` action that replaces it with the raw sequence. The raw sequence is the fallback if detection is wrong; it is never the default for a detected widget.

### 8.2 ag-grid

| Interaction | Recorded step | Step detail |
|---|---|---|
| Click a cell | `grid click cell` | Grid (element), row selector, column, never pixel coordinates |
| Find a row | Row selector = a cell text in a key column, for example `Name = "Rina"` | The recorder proposes the key column: the first column whose cell text is unique among the rows currently rendered; the user can change it |
| Read a cell | `grid read cell` into a variable, or an assertion `grid cell text equals` | Column header text is the column name, not the index |
| Row not rendered | Step includes `scroll until row appears` with a bounded scroll limit | Limit is shown in the options column; failure message names the row selector and the limit reached |
| Wait for data | `wait for rows` before the first grid step | Added automatically after navigation to a page where a grid is detected |

Rules:

- If the chosen row selector matches more than one row, the step shows `Ambiguous: matches 2 rows` and offers a second key column (same style as R4.5).
- Row index is offered only as an explicit user choice, labelled `Fragile: row position`.
- Column identification by header text; if two headers are identical, show the position hint and the same ambiguity message.
- Virtualization is invisible to the user: the step reads as "click cell Status of row Name = Rina", and the engine decides whether to scroll (R18.3).

### 8.3 Date pickers

| Case | Recorded step | UI |
|---|---|---|
| Picker detected (Angular Material, PrimeNG calendar, React multi-date picker) | One `set date` step with a value | Value editor shows a date input and a format hint; the step row reads `Set date  Start date  2026-12-15` (R18.4) |
| Picker not detected | Raw click sequence | Row carries the hint `Date picker not recognized. Recorded as clicks`; user can edit to a `type` step if the field accepts text |
| Month and year navigation clicks | Not recorded when `set date` is used | The recorder discards the calendar-internal clicks of the same interaction |
| Date from data | Value may be a placeholder (R7.1) | Same placeholder validation as any value (R2.5) |

Rules:

- The stored value format is shown next to the field, and the format the page displays is shown in the step detail, so a mismatch is visible before the run.
- A date range picker records two values in one step, labelled `from` and `to`.

### 8.4 Overlays, dialogs, menus, snackbars

- Dialog, menu, select-in-portal, and snackbar interactions are recorded against the element, not against the component root (R18.5).
- The step detail shows `Waits for animation to finish` as read-only information (D10); the user does not add sleeps.
- A step recorded inside an overlay shows the overlay as a context chip, for example `In dialog "Confirm"`, so the target text is not read out of context.
- A fixed-time wait added by hand is flagged (R8.4) and the flag text suggests waiting for the overlay element instead.

## 9. Accessibility (WCAG 2.2 AA)

Target: WCAG 2.2 AA for the core flows (NFR-8). The accessibility target covers noj-test's own UI; the page under test is out of scope.

Core flows: (1) first run (3.1), (2) record (3.2), (3) edit steps in the table, (4) run and read results, (5) fix a failed step (3.3), (6) review healing (3.4), (7) manage environments.

Per flow, confirm:

- [ ] Text contrast >= 4.5:1 (large text >= 3:1); UI component and focus indicator contrast >= 3:1, in light and dark
- [ ] Every control operable by keyboard alone; logical order; no traps (SC 2.1.1, 2.1.2)
- [ ] Visible focus on every focusable element; focus not hidden by sticky bars or panels (SC 2.4.7, 2.4.11)
- [ ] Accessible name, role, and state on all controls; icon-only buttons named (SC 4.1.2)
- [ ] Status never by color alone: Passed, Failed, Healed, Skipped carry icon and text (SC 1.4.1)
- [ ] Dynamic updates announced without moving focus: run progress, step results, recorder step added, toasts (`aria-live`, SC 4.1.3)
- [ ] Form fields labelled; errors identified in text and linked to the field (SC 3.3.1, 3.3.2)
- [ ] Every drag has a non-drag path: move up and down commands, `Alt+Up` and `Alt+Down` (SC 2.5.7; R2.4)
- [ ] Pointer targets >= 24x24 CSS px or sufficiently spaced (SC 2.5.8)
- [ ] Information entered earlier is not asked again: start URL and profile are remembered per workspace (SC 3.3.7)
- [ ] Help (shortcut reference, documentation link) is in the same top-bar position on every screen including Welcome, immediately before the theme toggle at the far right (SC 3.2.6)
- [ ] Theme toggle and Help are in the top bar, never floating over content
- [ ] Dark and light both pass the contrast contract in section 10
- [ ] Usable at 200% zoom and at minimum window size with reflow, no horizontal scroll in core flows (SC 1.4.4, 1.4.10); layout survives Windows display scaling of 100-200% (R12.7)
- [ ] Virtualized step table and history list expose row count and position to assistive tech
- [ ] Screen-reader pass (NVDA and Narrator on Windows) for each core flow: completable, announcement order sensible
- [ ] Reduced-motion setting honored; no flashing content

Automated checks (`axe-core` in component and end-to-end tests) run in CI; manual audit per release; evidence is stored with the release test records and not in this document. Test approach: [testing-strategy.md](../engineering/testing-strategy.md).

Sizing: layouts use CSS px and relative units; icons are vector; verify at 100%, 125%, 150%, 175%, 200% and at the minimum window size 960 x 600.

## 10. Theming, tokens, and fonts

- Themes: two, dark and light, with the same semantic token set. Dark is the shipped default (`:root`); light is `:root[data-theme="light"]`.
- The user's choice, made with the toggle in the top bar (far right on Workspace, in the header on Welcome), is stored by `/ui` in the webview's own `localStorage` under `nodra-theme` (`ui/src/lib/theme.svelte.ts`) — never in the workspace or the `.noj-test/` folder — and wins over the default. The mockups follow the OS first (`prefers-color-scheme`), then the saved choice; the app does not read the OS setting, so a first run is always dark.
- Tokens: three layers (primitive, semantic, component). Product UI uses semantic and component tokens only, never primitives. One tokens file, no copies: `.opendesign/testlite-ui/tokens.css` is the source for the mockups and ships to `ui/src/lib/tokens.css`, where the only value-level difference is the two `@font-face` `src` URLs (`/fonts/…`, root-absolute for the Vite/Tauri origin instead of the mockups' relative path).
- Contrast contract (WCAG 2.2 AA, both themes, worst case over `--bg`, `--panel`, `--surface` plus hover and selected-row tints). Measured worst cases:
  - Text tokens (`--muted`, `--meta`, `--success`, `--warn`, `--danger`, `--accent-fg`) >= 4.5:1 (lowest 4.55:1: dark `--meta`; lowest in light 4.70:1: `--meta`).
  - Status badge text on its own 8% tint >= 4.5:1 (lowest 4.55:1: dark Running; lowest in light 4.69:1: Passed).
  - `--border-control` >= 3:1 against the surfaces (lowest 3.81:1); against a button's own background including hover >= 3:1 (lowest 3.24:1, dark hover).
  - `--focus` >= 3:1 (lowest 5.83:1).
  - White on the primary button >= 4.5:1 at rest (4.7:1), hover (5.7:1) and active (6.4:1).
  - Badges: icon and text always, never color alone (SC 1.4.1).
  - Re-check these numbers whenever a primitive changes.
- Fonts: Inter Variable and JetBrains Mono, both SIL OFL, bundled with the app and loaded by `@font-face` from local files; no CDN, no network. Weights 510 and 590 require the variable font.
- Focus: one focus ring recipe for all focusable elements (SC 2.4.7, 2.4.11).
- Motion: reduced-motion setting honored; status animation only to communicate running state.
- Windows High Contrast (`forced-colors: active`): focus, selection, the current page, badges, banners and dialogs keep a visible border, underline or system-color edge; icons are pinned to system colors. Meaning never depends on a tint.
