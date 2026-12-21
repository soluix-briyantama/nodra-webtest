# Design System

> **Status:** Proposed 2026-12-16. Contract between the static mockups in `.opendesign/testlite-ui/` and the Svelte UI in `/ui`. [ui-guidelines.md](ui-guidelines.md) owns behavior, copy, and accessibility rules; this file owns tokens, files, and components. Requirement criteria are cited by token only; see [requirements.md](../product/requirements.md).

Mockup directory below: `MD = .opendesign/testlite-ui/`. Mockup data is fictional (shop-regression workspace, checkout test).

## 1. Files

| File | Role |
|---|---|
| `MD/tokens.css` | Source of truth. Three token layers, both themes, `@font-face`. Ships to `ui/src/lib/tokens.css` (only the two `@font-face` `src` URLs become root-absolute `/fonts/...`) |
| `MD/theme.css` | Shared control rules: one focus recipe, `.btn`, `select`, status badge colors (`.b.*`) |
| `MD/shell.css` | App grid (`body.app`), top bar, sidebar, main, inspector, footer, step table, locator `ol`, `.banner`, reflow at 1200 px |
| `MD/components.css` | Component layer: `--cmp-*` properties and component rules. Class API table at the top of the file |
| `MD/theme.js` | Sets `data-theme` on `<html>`: saved choice, else OS; `?theme=` for previews. Appends the toggle after the Help button in `header.top` |
| `MD/icons.css` | One CSS-mask icon per meaning (`.ic .ic-check` ...), drawn from `currentColor`; no network, works from `file://` and the Tauri origin |
| `MD/forced-colors.css` | `@media (forced-colors: active)` rules: Windows High Contrast; restores focus, selection, badge and banner edges with system colors |
| `MD/grid.js` | Keyboard model for every `[role=grid]`: roving tabindex, arrows, Home/End, Ctrl+Home/End, row select |
| `MD/tabs.js` | Keyboard behavior for every `[role=tablist]`: click, arrows with wrap, Home/End, automatic activation; used by `paused-run.html` |
| `MD/dialog.js` | Dialog behavior for the mockups: open, focus trap, `inert` background, `Esc`, focus return |
| `MD/fonts/` | Inter Variable and JetBrains Mono (`.woff2`, latin) with `OFL-Inter.txt`, `OFL-JetBrainsMono.txt` |
| `MD/welcome.html`, `index.html`, `recording.html`, `result-passed.html`, `paused-run.html`, `empty-workspace.html`, `healing-review.html`, `save-test-dialog.html` | Screen mockups (section 6) |
| `MD/components.html` | Component catalog: every component with its states, light and dark |
| `MD/preview*.png` | Review screenshots (`preview.png`, `preview-<screen>-<theme>.png`). Generated, not a source; never referenced by pages |

CSS include order in every page: `tokens.css`, `theme.css`, `shell.css`, `components.css`, `icons.css`, `forced-colors.css` (last, so it wins). Then `theme.js` in `<head>` and `grid.js` (`defer`) only on pages with a `role=grid`.

## 2. Token layers

| Layer | Contents | Used by |
|---|---|---|
| Primitive | Raw values: `--gray-*`, `--indigo-*`, `--green-*`, `--amber-*`, `--red-*`, plus type, space, radius, layout, motion values | `tokens.css` only |
| Semantic | Roles that re-resolve per theme: `--bg`, `--fg`, `--accent`, `--status-*` | Pages, `shell.css`, `theme.css`, `components.css` |
| Component | `--btn-*` in `tokens.css`; `--cmp-*` in `components.css` (reference semantic tokens only) | Component rules |

Rules: no hex, `rgb()`, or primitive outside `tokens.css`; no inline `style`; no raw `px` for font size, radius, or color where a token exists. Dark is the default (`:root`); light overrides only what differs (`:root[data-theme="light"]`).

### 2.1 Semantic groups

| Group | Tokens |
|---|---|
| Surface | `--bg`, `--panel`, `--surface` |
| Text | `--fg`, `--fg-2`, `--muted` (secondary), `--meta` (tertiary: labels, timestamps) |
| Border | `--border`, `--border-soft`, `--border-control` (buttons, inputs; >= 3:1) |
| Interaction | `--hover`, `--hover2`, `--sel` (selected row tint) |
| Accent | `--accent`, `--accent-hover`, `--accent-active`, `--accent-on` (text on accent), `--accent-fg` (accent as text or icon), `--focus` |
| Signal | `--success`, `--warn`, `--danger` |
| Status (fg + bg each) | `--status-{passed,failed,healed,skipped,errored,running,paused}-fg` and `-bg`. Fg maps: passed `--success`, failed and errored `--danger`, healed and paused `--warn`, skipped `--muted`, running `--accent-fg`. Bg is the fg at 8% via `color-mix`. Disabled has no status token; it uses `.b.off` with muted tones |
| Button (component) | `--btn-bg`, `--btn-bg-hover`, `--btn-fg`, `--btn-border`, `--btn-pri-bg`, `--btn-pri-bg-hover`, `--btn-pri-bg-active`, `--btn-pri-fg` |

### 2.2 Other token groups

| Group | Tokens and values |
|---|---|
| Font family | `--font-body` Inter Variable, then system stack; `--font-mono` JetBrains Mono, then system mono |
| Type size | `--text-2xs` 11, `--text-xs` 12, `--text-sm` 14, `--text-base` 16, `--text-lg` 18, `--text-xl` 24, `--text-2xl` 32 (px) |
| Weight, leading | `--weight-regular` 400, `--weight-medium` 510, `--weight-semibold` 590 (variable font required); `--leading-body` 1.5, `--leading-code` 1.6; `--tracking-display` -0.022em, `--tracking-label` 0.06em |
| Space | `--space-1` 4, `-2` 8, `-3` 12, `-4` 16, `-5` 20, `-6` 24, `-8` 32, `-12` 48 (px) |
| Radius | `--radius-sm` 6 (buttons, inputs), `--radius-md` 8 (cards, tables), `--radius-lg` 12 (panels), `--radius-pill` 9999 |
| Motion | `--motion-fast` 150 ms, `--motion-base` 200 ms, `--ease-standard` cubic-bezier(0.2, 0, 0, 1) |
| Layout | `--win-min-w` 960, `--win-min-h` 600, `--topbar-h` 44, `--statusbar-h` 28, `--sidebar-w` 232, `--inspector-w` 320, `--row-h` 36, `--control-h` 28 (px) |
| Overlay | `--z-sticky` 10, `--z-overlay` 100, `--z-toast` 200; `--scrim`; `--dialog-w` 480, `--toast-w` 360, `--palette-w` 560 (px); `--elev-overlay` (shadow + 1 px border) |

### 2.3 Primitive to semantic (core tokens)

| Token | Dark | Light |
|---|---|---|
| `--bg` | `--gray-900` | `--gray-0` |
| `--panel` | `--gray-850` | `--gray-100` |
| `--surface` | `--gray-800` | `--gray-75` |
| `--fg` | `--gray-50` | `--gray-850` |
| `--fg-2` | `--gray-200` | `--gray-700` |
| `--muted` | `--gray-300` | `--gray-600` |
| `--meta` | `--gray-400` | `--gray-550` |
| `--border-control` | `--gray-500` | `--gray-450` |
| `--focus` | `--indigo-300` | `--indigo-600` |
| `--accent-fg` | `--indigo-300` | `--indigo-650` |
| `--success` | `--green-400` | `--green-700` |
| `--warn` | `--amber-400` | `--amber-700` |
| `--danger` | `--red-400` | `--red-700` |

`--accent` (`--indigo-500`) and `--accent-on` (`--gray-0`) are the same in both themes.

## 3. Contrast contract

WCAG 2.2 AA in both themes, worst case over `--bg`, `--panel`, `--surface` plus hover and selected-row tints: text tokens (`--muted`, `--meta`, `--success`, `--warn`, `--danger`, `--accent-fg`) >= 4.5:1; `--border-control` >= 3:1; `--focus` >= 3:1; white on `--btn-pri-bg` (rest, hover, active) >= 4.5:1. Status is always icon plus text, never color alone (SC 1.4.1). Measured worst cases (2026-12-16): text 4.55:1 (dark `--meta`), badge text on its 8% tint 4.55:1 (dark Running), `--border-control` 3.81:1 on surfaces and 3.24:1 against a hovered button, `--focus` 5.83:1, white on primary button 4.7:1 / 5.7:1 / 6.4:1 (rest / hover / active); the full list is in section 10 of ui-guidelines.md. Re-check whenever a primitive changes; the header comment in `tokens.css` carries the same rule.

## 4. Layout and reflow

| Item | Value |
|---|---|
| Minimum window | 960 x 600 logical (CSS) px: `--win-min-w`, `--win-min-h` |
| Breakpoint | 1200 px. Media queries cannot read custom properties, so `shell.css` repeats the literal |
| >= 1200 px | Columns `--sidebar-w`, `1fr`, `--inspector-w`; rows `--topbar-h`, `1fr`, `--statusbar-h`. Areas: `"top top top" "nav main aside" "foot foot foot"` |
| 960 to 1199 px | Columns `--sidebar-w`, `1fr`; side panel moves under main (row `minmax(120px, 34%)`). Areas: `"top top" "nav main" "nav aside" "foot foot"` |
| Content rule | Grid children use `minmax(0, 1fr)`; content wraps and never forces width; no horizontal scroll at 1440 x 860 or 960 x 600 |
| Chrome sizes | Top bar, status bar, sidebar, inspector, and row height come from the layout tokens, not from literals |

Enforcement in `/ui`: set `minWidth: 960` and `minHeight: 600` on the main window in `src-tauri` (the two window keys only; nothing else is specified here). CSS must still hold at the minimum without relying on the window limit.

## 5. Component inventory

Class API lives in the header comment of `components.css`; classes below are checked against `components.css`, `shell.css`, `theme.css`. Catalog anchors are ids in `MD/components.html`. Guideline sections refer to [ui-guidelines.md](ui-guidelines.md).

| Component | Class API | ARIA / keyboard | States | Shown in | Guideline |
|---|---|---|---|---|---|
| Button | `.btn`, `.btn.pri`, `.btn.stop` | Native `button`; Enter/Space; name is a verb | default, hover, active, focus-visible, disabled | `components.html#button` | 2, 9 |
| Icon button | `.btn.icon`, `.btn.icon.sm`, `data-tip` | `aria-label` required; tooltip on hover and focus; target >= 24 x 24 | same as Button | `components.html#button` | 9 |
| Input / cell editor | `.field`, `.input`, `.field-error`, `.cell-edit` | Visible `label for`; error via `aria-invalid` + `aria-describedby`; cell: Enter/F2 opens, Enter commits, Esc cancels | default, hover, focus, disabled, readonly, invalid | `components.html#input` | 2, 9 |
| Select | `select.input` | Native `select`; invalid like Input | default, focus, disabled, invalid | `components.html#select` | 2 |
| Status badge | `.b` + `.pass` `.fail` `.heal` `.skip` `.err` `.run` `.pause` `.off` | Icon (`aria-hidden`) + text; running animates only with `prefers-reduced-motion: no-preference` | Passed, Failed, Healed, Skipped, Errored, Running, Paused, Disabled | `components.html#badge` | 2 (status icons) |
| Chip | `.chip`, `.chip.widget`, `.chip.context`, `.chip.warn` | Static; icon + text; never required to understand a step | widget, context, warn | `components.html#chip` | 8 |
| Step table (+ row actions) | `table.steps` in `body.app`, `td.act`, `.row-actions` | `role=grid`, `aria-rowcount`, `aria-rowindex`, one roving `tabindex=0`; row actions `role=group` `aria-label="Row actions"`, Alt+Up / Alt+Down move | row hover, focus-within, selected, disabled step | `index.html`, `components.html#rows` | 2 |
| Locator list | `ol` (shell.css), `.locators` | `aria-label`; rank, kind, value, match count, flags; Move up / Move down buttons | default, first, last | `index.html`, `components.html#rows` | 2 |
| Banner | `.banner`, `.is-warn`, `.is-rec`, `.is-info`, `.is-restricted` | Actionable: `role=region` + `aria-label`; else `role=status`; no auto-dismiss | warn, rec, info, restricted | `components.html#banner`, `recording.html` | 2 |
| Dialog | `.scrim > .dialog`, `.dialog-head`, `.dialog-title`, `.dialog-body`, `.dialog-foot` | `role=dialog`, `aria-modal`, labelled and described; focus trap; focus returns; Esc cancels; primary is a verb | form, destructive | `components.html#dialog`, `save-test-dialog.html` | 2, 3.2 |
| Toast | `.toast-region > .toast`, `.is-info`, `.is-success`, `.is-error` | info/success `role=status` auto-dismiss 5 s; error `role=alert`, persistent, Dismiss button | info, success, error | `components.html#toast` | 2 |
| Command palette | `.palette`, `.palette-list` | `role=dialog`; input `role=combobox`; list `role=listbox`, options `aria-selected`; Up/Down, Enter, Esc | open, active option | `components.html#palette` | 2, 5 |
| Empty state | `.empty` | One sentence + one primary action | three areas | `components.html#empty`, `empty-workspace.html` | 7 |
| Splitter / icon rail | `.splitter`, `.rail`, `.rail .dot` | Splitter: `role=separator`, `tabindex=0`, `aria-orientation`, `aria-valuenow/min/max`, `aria-controls`; arrows, Home/End, Enter collapse. Rail: icon buttons with `aria-label`, `aria-current` | default, hover, focus; rail current | `components.html#splitter` | 1, 2 |
| Tabs | Defined in `paused-run.html` (page-level, tokens only); behavior in `tabs.js` | WAI-ARIA tabs: `role=tablist`, `tab`, `tabpanel`; arrows move, Home/End | selected, focus | `paused-run.html` | 4.2 |
| Healing candidate row | Defined in `healing-review.html` (page-level, tokens only) | Row with candidate locator, confidence value and reason as text, `Use candidate N` and `Open step` buttons; nothing applied automatically (3.4); no color-only meaning | default, focus | `healing-review.html` | 3.4, 4.3 |

Tabs and Healing candidate row are not in `components.css`; if a second screen needs either, move the rules to `components.css` and add a row to its class API table.

## 6. Screen inventory

| Mockup | Screen | Flow ([app-flow.md](app-flow.md)) | Guideline section |
|---|---|---|---|
| `welcome.html` | Welcome | Launch without workspace | 3.1, 7 |
| `index.html` | Workspace (editor); also failed result (step 4) | Open, save; end of run | 1, 4.1 |
| `recording.html` | Recording | Toolbar Record | 3.2, 8 |
| `result-passed.html` | Result: passed | End of run | 4.2 |
| `paused-run.html` | Run in progress, paused on failed step | Toolbar Run; end of run | 3.3, 4.2 |
| `empty-workspace.html` | Empty workspace | Create workspace | 3.1, 7 |
| `save-test-dialog.html` | Save test dialog | Recording stop | 3.2, 2 (Dialog) |
| `healing-review.html` | Healing review (Fase 3) | After a healed run | 3.4, 4.3 |
| `components.html` | Component catalog | Reference only, not a product screen | 2 |

## 7. Svelte hand-off rules

- One `tokens.css`, copied from `MD/tokens.css` to `ui/src/lib/tokens.css` (adjusting only the two `@font-face` `src` URLs to `/fonts/...`). No second token file, no per-component copies of token values.
- Theme: attribute `data-theme` (`dark` or `light`) on `<html>`. Dark is the shipped default in `/ui`; the user's choice is persisted in `localStorage` (`nodra-theme`) via `ui/src/lib/theme.svelte.ts`, never in the workspace (section 10 of ui-guidelines.md).
- No Tailwind or UI-kit dependency is assumed; the mockups are plain CSS. Port `shell.css` and `components.css` as they are or as scoped Svelte styles that use the same tokens.
- Dialog: focus trap, `inert` on the background, `Esc` cancel, and focus return live in one dialog component (mockup reference: `dialog.js`). Pages never re-implement them.
- Step table keeps the grid ARIA contract (section 2 of ui-guidelines.md): `role=grid`, `aria-rowcount` including the header, `aria-rowindex`, one `tabindex=0` cell, focus ring never clipped.
- Fonts load from local files by `@font-face` (`fonts/`); no CDN, no network. Ship the two OFL license files.
- A new token goes into `tokens.css` first (semantic, then component), then into `components.css`. Components never read primitives.
- Icons are `<i class="ic ic-NAME" aria-hidden="true">` with a visible text label or an `aria-label` on the button; never a text glyph. The `/ui` icon set may swap the drawings, keeping the names and the text labels. In forced-colors mode icons are pinned to system colors (`forced-colors.css`).
- Windows High Contrast: every state carried by a tint or a shadow needs a border, underline, or `Highlight` edge in `forced-colors.css`. Check with DevTools: Rendering, emulate CSS media feature `forced-colors: active`.

## 8. Known gaps and open items

| Item | State |
|---|---|
| Restricted-mode banner copy | Placeholder. Section 6 of ui-guidelines.md has no string for it (R14.4, Fase 4); owner to confirm |
| Command palette binding `Ctrl+K` | Proposal, validated in usability checks |
| Row-actions icons | Drawn in `icons.css` (stroke 2, 24 px grid); a designer can replace the drawings without renaming |
| Windows High Contrast | Checked in Chromium emulation only (system palette via CDP); not on a real Windows contrast theme or NVDA |
| Healing candidate confidence thresholds | Not specified in requirements (R16.3); the mockup shows illustrative values only |
