# 0011. IPC types generated with ts-rs

## Status

Accepted (2026-12-16).

## Context

Command payloads cross the Tauri IPC boundary as JSON. The UI must see the same shapes the Rust side sends, including the error code set, or a renamed field fails only at runtime. [Tech stack TS-§3](tech-stack.md) left the generator open until the first IPC commands existed; E01 adds them (workspace open, create, recent, reload).

Constraints: `noj-core` must not depend on Tauri or on UI tooling ([clean architecture CA-§8](clean-architecture.md)); the generated types must be reviewable in a PR; CI must fail when Rust and TypeScript disagree.

## Decision

- Use `ts-rs` 12. DTOs live in `src-tauri/src/dto.rs` and derive `ts_rs::TS` with `#[ts(export)]`.
- `ErrorCode` lives in `noj-core` and derives `TS` only behind the optional cargo feature `ts`; `src-tauri` enables it, so the core never depends on Tauri and has no `ts-rs` in its default tree.
- Output goes to `ui/src/lib/ipc/generated/` (set by `TS_RS_EXPORT_DIR` in `.cargo/config.toml`). The files are committed and excluded from lint.
- `cargo test --workspace` regenerates them; CI then fails if `git status --porcelain -- ui/src/lib/ipc/generated` is not empty.
- The UI imports the types only through `ui/src/lib/ipc/index.ts`, the single module that touches `@tauri-apps/api`.

## Consequences

- Adding or renaming a DTO field requires committing the regenerated files; stale types fail CI.
- Types are one-way (Rust to TypeScript). Arguments sent from the UI are plain camelCase objects checked by the Rust command signature.
- `describeError` in the UI switches exhaustively over the generated `ErrorCode`; a new code is a compile error until it has a message.

## Alternatives considered

- `tauri-specta`: generates typed command wrappers, but only release-candidate versions exist for Tauri 2; rejected until a stable release.
- Hand-written TypeScript types: no tooling, but drift is silent; rejected.
