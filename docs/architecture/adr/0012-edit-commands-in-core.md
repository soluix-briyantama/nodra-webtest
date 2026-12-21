# 0012. Edit commands live in `noj-core`

## Status

Accepted (2026-12-16).

## Context

The step editor needs add, duplicate, delete, move, enable and field edits with undo and redo that return the exact same state (R2.3). Business rules belong in the core, not in the UI ([coding standards §10.8](../../engineering/coding-standards.md)), and the file model must stay the single source of truth (D7). A test is parsed, validated and saved in Rust; unsaved edits already live in the Rust session.

## Decision

- Every edit is an `EditCommand` (`noj-core::edit`), applied by the pure function `apply(&mut Test, &EditCommand) -> Result<Applied, EditError>`. It validates first and mutates only on success.
- `Applied` carries `undo`, `redo` (both `EditCommand`s) and a human `label`. Undo of a field edit is `ReplaceStep` with the old step; undo of a delete is `InsertStep`. These two low-level variants exist only as inverses.
- One IPC command applies a command and returns `{test, undo, redo, label}`.
- The UI undo stack stores the inverse commands Rust returned. It never mutates steps itself.
- Unsaved state lives in the Rust session; nothing is written until save.
- Text typed in a cell stays local to the DOM until it is committed, so keystrokes cause no IPC.

## Consequences

- One implementation of the rules, covered by Rust tests including a seeded random undo/redo sequence.
- One round trip per committed edit; the UI cannot validate an edit on its own and shows the message Rust returns.
- Step ids come from `next_step_id` (highest `s<n>` plus one); a deleted highest id can be reused.
- `InsertStep` and `ReplaceStep` carry a whole step; the UI treats it as opaque JSON and unknown keys survive.

## Alternatives considered

- A TypeScript mirror of the commands: duplicates the logic and drifts from the Rust model; rejected.
- Snapshot-based undo (whole test per entry): simple but costs memory and IPC payload on 1,000-step tests; rejected.
