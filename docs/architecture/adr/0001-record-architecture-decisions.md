# 0001. Record architecture decisions

## Status

Accepted

## Context

The requirements bind twelve cross-cutting decisions (D1-D12) and leave nine open (OP-1..OP-9). Several numeric targets are proposals until the Fase 0 prototype measures them (D11). Choices made in Fase 0 and later must stay discoverable, and the reasoning behind a still-unproven number or crate must be visible when the proof arrives.

## Decision

Record every architecturally significant decision as an ADR in `docs/architecture/adr/`, using MADR-lite: Status, Context, Decision, Consequences, Alternatives considered. Numbering is sequential and never reused. An ADR is written when a decision:

- affects more than one crate or layer ([clean architecture](../clean-architecture.md)),
- is hard or costly to reverse (file format, port contract, sandbox model), or
- resolves or defers an Open Point from the requirements.

Accepted ADRs are immutable except for typo fixes; a new ADR replaces them and the old one is marked `Superseded by NNNN`. Proposed ADRs name the gate that flips them. Requirement tokens (R5.4, D2, NFR-3) are linked by token, not restated.

## Consequences

- Positive: one place to find why something is the way it is; open gates (R12.8, OP-4) are explicit.
- Negative: small writing overhead per decision; mitigated by the 30-80 line limit.
- ADRs carry no work status; progress lives in the planning docs ([epic breakdown](../../planning/epic-breakdown.md)).

## Alternatives considered

- **Decisions only in commit messages or pull requests**: lost after merge and hard to search.
- **One large architecture document**: goes stale, mixes settled and open decisions, no per-decision history.
- **Heavier templates (full MADR, Y-statements)**: more ceremony than a small team needs.
