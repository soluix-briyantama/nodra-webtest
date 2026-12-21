# 0010. YAML crate: serde-saphyr

## Status

Accepted (2026-12-16). Settles the open point of [ADR-0005](0005-text-workspace-and-sqlite-split.md) and TS-§7.

## Context

Workspace files are YAML ([R1.3](../../product/requirements.md)): stable key order, clean Git diffs, readable errors for hand-edited files. `serde_yaml` is archived. The choice must stay behind `noj-store` (`yaml::{to_yaml, from_yaml}`). Unknown keys must survive a load and save ([NFR-10](../../product/requirements.md)); `noj-core` carries them in `Extra = serde_json::Map<String, serde_json::Value>` through `#[serde(flatten)]`, so the core needs no YAML dependency.

## Decision

Use `serde-saphyr` 3.1.0 with `ser_options! { indent_step: 2, no_lang_directive: true }`. `serde_norway` was not evaluated: `serde-saphyr` passed every test.

Test results (golden files in `crates/noj-store/tests/golden/`, tests in `tests/yaml_golden.rs`):

1. **Round-trip bytes.** `workspace-minimal.yml`, `workspace-full.yml` and `workspace-unknown-keys.yml` parse into `noj_core::Workspace` and re-emit byte-identical. Unknown values keep their types through `serde_json::Value`: `1.0` stays `1.0`, `1` stays an integer, string `"007"` is re-quoted, bool `on:` as a key is re-quoted as `"on"`.
2. **Key order.** Known keys follow struct declaration order; `variables`, `profiles` and `permissions` (`BTreeMap`) are written sorted. Unknown keys (`zzz`, `aaa`) come after the known keys in their original relative order (`serde_json` `preserve_order`).
3. **Parse errors.** `name: [unclosed` yields `StoreError::Parse` with line 2, column 7: `cannot parse noj-test.workspace.yml at line 2, column 7: error: line 2 column 7: expected string scalar`, followed by a snippet.
4. **Output format.** LF only, 2-space indent, exactly one trailing `\n`, no BOM, no `%YAML` directive. `from_yaml` strips a leading BOM on read.

Canonical style is block style with sequences not indented under their key (`compact_list_indent`, the crate default). Flow-style spellings (`[a, b]`, `{k: v}`) are read and normalized to block style on the next save.

Unknown-key rule: kept **after the known keys** of the same map, in their original relative order. This deviates from the earlier standard ("original position"): serialization is struct-driven, and tracking source positions would need a lossless syntax tree. Reordering happens once, on the first save, and is then stable.

Error mapping: parse failures are `Parse { path, line, column, message }`; serialization failures are `InvalidArgument` (a bug in the value, not in a file).

## Consequences

- Hand-written flow style and unknown-key position change on first save; later saves are byte-stable.
- Strict typing: quoted scalars never coerce into numbers, null never fills a `String` (use `Option`), duplicate keys are rejected.
- No comment preservation (`Commented<T>` exists but is unused); comments in hand-edited files are lost on save.
- Swapping the crate touches `noj-store/Cargo.toml` and `yaml.rs`; the golden files catch any format drift.

## Alternatives

- `serde_yaml` 0.9.34: archived, deprecated.
- `serde_norway` 0.9.42: maintained fork of `serde_yaml`; kept as the fallback, not needed.
- Lossless editing (`yaml-edit` style): preserves comments and positions but needs a second typed layer; rejected as over-built for E01.
