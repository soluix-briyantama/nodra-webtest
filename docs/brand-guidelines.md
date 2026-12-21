# Brand Guidelines — Nodra - NOJ Test

> **Product:** Nodra - NOJ Test (`nodra-webtest`)
> **Related:** [Design System](design/design-system.md) · [UI Guidelines](design/ui-guidelines.md)

## 1. Brand Essence & Visual Lineage

Nodra - NOJ Test is a fast, local-first browser test automation workbench: no ceremony, no bloat, direct verification.

The visual identity adapts the architectural minimalism of `@noj.coffee` (deep midnight navy surface, crisp pure-white monoline trapezoid monogram, wide-tracked geometric uppercase wordmark) into a **navy-indigo hybrid** aligned with Nodra's obsidian-and-indigo desktop UI.

- **Mark (`canopy-n-monogram`):** A single continuous stroke fuses the architectural `@noj.coffee` trapezoid with a **node-graph letter N**: the flared base leg, the narrow top bar and the right leg are simultaneously the left stroke, top bar and right stroke of the **N**, closed by an indigo diagonal from the top-left apex down to the bottom-right vertex. Four **Connected Nodes** (Nodra's identity symbol) sit on the vertices — two white hollow rings on the left leg and top bar, one indigo hollow ring on the top-right, one solid indigo disc at the verification vertex. A faint indigo base rail completes the trapezoid silhouette. No literal bugs, magnifying glasses, or clip-art.
- **Canonical geometry (`viewBox 0 0 512 512`):** vertices `A(120, 380)`, `B(176, 132)`, `C(336, 132)`, `D(392, 380)`. Strokes `27` (white frame) / `28` (indigo diagonals) / `17` (base rail at `30%` opacity), `round` caps and joins; hollow rings `r=23` with `stroke-width=14` — every stroke stops `30px` short of the ring it enters, so each node reads as a clean knockout at every size — solid disc `r=26` at `D`. Rendered ink spans `x 90..418, y 102..410` (`328×308`, ~64% of the tile).
- **Standalone mark viewBox** is `62 62 384 384` (not the full `0 0 512 512`), which keeps the mark's optical size equal to the wordmark in both lockups and to the inline `BrandMark` at `22px`/`32px`.
- **App Icon Tile (`512×512`):** Rounded squircle (`rx="112"`) in Midnight Navy `#0A1128` with a subtle `3px` inner highlight stroke (`#828FFF` at `22%` opacity).

## 2. Color Palette

Midnight Navy (`#0A1128`) anchors the brand icon tile and marketing/collateral surfaces. The desktop application UI retains its existing obsidian surface tokens in `ui/src/lib/tokens.css` (derived from `.opendesign/testlite-ui/tokens.css`, `--bg: #08090a`) so existing WCAG 2.2 AA contrast contracts remain unchanged.

| Role | Name | Hex | UI Token Mapping | Usage |
|---|---|---|---|---|
| Brand Primary Surface | Midnight Navy | `#0A1128` | Brand tile / collateral | App icon squircle fill, light-mode primary mark |
| Showcase Deep Navy | Deep Midnight | `#060E24` | Showcase only | Subtle background depth on brand gallery (never on icon tile) |
| Mark Primary (Dark) | Pure White | `#FFFFFF` | `--fg` (`#F7F8F8` in app UI) | Primary monogram strokes and wordmark on dark/navy surfaces |
| Accent (Dark) | Indigo Light | `#828FFF` | `--focus` / `--accent-fg` | Verification diagonal & node accent on dark/navy, `NOJ TEST` label |
| Accent (Light) | Indigo Core | `#5E6AD2` | `--accent` | Verification diagonal & node accent on light surfaces, `NOJ TEST` label |
| App Canvas (Dark) | Obsidian | `#08090A` | `--bg` | Desktop app background (`ui/src/lib/styles.css`) |
| App Panel (Dark) | Charcoal | `#0F1011` | `--panel` | Dialogs, panels, sidebars |
| App Secondary Text | Cool Gray | `#A3A8B1` | `--muted` | Secondary captions and metadata |

## 3. Typography

| Element | Font Stack | Weight | Transform | Letter-Spacing |
|---|---|---|---|---|
| Primary Wordmark (`NODRA`) | `'Inter Variable', Inter, system-ui, sans-serif` | `600` | Uppercase | `0.18em` |
| Secondary Label (`NOJ TEST`) | `'Inter Variable', Inter, system-ui, sans-serif` | `500` | Uppercase | `0.24em` |

## 4. Logo Suite Inventory

All master vector files live in `assets/brand/` and are static, self-contained SVGs (no scripts, external refs, or filter effects).

| Asset | Dimensions | Use Case |
|---|---|---|
| `assets/brand/nodra-app-icon.svg` | `512×512` | Canonical source for `cargo tauri icon` (`src-tauri/icons/`, with multi-frame 16–256 px `icon.ico` for crisp Windows DPI scaling) and web favicon (`ui/public/favicon.svg`) |
| `assets/brand/nodra-mark-dark.svg` | `128×128` | Standalone mark on dark obsidian (`#08090A`) or midnight navy (`#0A1128`) |
| `assets/brand/nodra-mark-light.svg` | `128×128` | Standalone mark on white or light surfaces |
| `assets/brand/nodra-mark-mono.svg` | `128×128` | Single-color `currentColor` mark for print, masks, and Windows High Contrast |
| `assets/brand/nodra-lockup-stacked-dark.svg` | `360×360` | Square hero, splash, social avatars, README dark mode |
| `assets/brand/nodra-lockup-stacked-light.svg` | `360×360` | Print, light docs, README light mode |
| `assets/brand/nodra-lockup-horizontal-dark.svg` | `480×128` | Headers, banners, slide decks on dark backgrounds |
| `assets/brand/nodra-lockup-horizontal-light.svg` | `480×128` | Headers, docs, invoices on light backgrounds |
| `ui/src/lib/components/BrandMark.svelte` | Inline SVG | In-app Svelte component using `currentColor` + `var(--focus)` (auto-adapts to dark, light, and `forced-colors`) |

## 5. Clear Space, Minimum Sizes & Usage Rules

- **Clear space:** Maintain at least `0.25×` the mark height on all four sides of any standalone mark or lockup.
- **Minimum sizes:**
  - App icon tile / standalone mark: `16px × 16px` (favicons, window title bars, compact toolbars).
  - Horizontal lockup: `120px` wide (below `120px`, use the standalone mark).
  - Stacked lockup: `96px` wide.
- **Accessibility & High Contrast:**
  - In-app marks rendered next to visible product text are decorative (`aria-hidden="true"`).
  - Under `@media (forced-colors: active)`, `BrandMark.svelte` inherits system `currentColor` cleanly.

### Do / Don't

| Do | Don't |
|---|---|
| Use `nodra-app-icon.svg` as the single source when regenerating `src-tauri/icons/` | Stretch, skew, or rotate the canopy-N monogram |
| Place dark-variant assets on `#0A1128` or `#08090A` surfaces | Apply drop shadows, neon glows, or multi-stop gradients to the icon tile |
| Use `nodra-mark-mono.svg` for single-ink print or high-contrast masks | Place the indigo accent stroke on low-contrast mid-gray backgrounds |
| Keep `NODRA` and `NOJ TEST` uppercase with their specified letter-spacing | Substitute the monogram with literal bug, magnifying glass, or test-tube icons |
