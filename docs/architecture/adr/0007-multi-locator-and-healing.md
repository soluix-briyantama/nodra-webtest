# 0007. Multi-locator elements and confirm-to-heal

## Status

Accepted (D5). Multi-locator targeting ships in Fase 1B (R4); healing ships in Fase 3 (R16).

## Context

The reference apps have almost no `data-testid` (R18, OP-9), and UI changes break single-selector tests, which is the main maintenance cost of Selenium suites. An element needs more than one way to be found, ordered by how stable each is. Automatic silent repair would hide real regressions, so any change to files needs the user.

## Decision

- An **element** is a named entry in `elements/*.yml` holding an ordered list of locators (R4.1). A step target references an element by name or holds an inline locator list (R4.2).
- **Locator kinds**: test id (configurable attribute, default `data-testid`), role with accessible name, label, visible text, placeholder, CSS, XPath, relative position (R4.3).
- **Ranking**: test id, role+name, label, text, CSS, XPath, configurable per workspace (R4.4). The recorder captures all candidates and picks the primary by this order (R3.3); the picker shows match counts and flags ambiguous locators (R4.5).
- **Resolution** runs in `noj-engine`, through the driver port, one locator at a time in rank order, inside the auto-wait window (D10). Resolution code is a single injected function shared with the recorder, picker, and locator tester ([ADR-0006](0006-recorder-by-injection.md)).
- **Healing** (Fase 3): when the primary fails and a lower-ranked locator succeeds, the run continues, the fallback is recorded in the step result, and the step is marked "healed" (R16.1). After the run, healed steps are listed and promotion of the working locator is proposed; the file changes only when the user accepts (D5, R16.2).
- When every locator fails, candidates are proposed by similarity (same role and name, same text, nearby test id) with a confidence score and are never auto-applied (R16.3).
- Healing is deterministic and local: heuristics only, no model, no network (R16.5, D8).
- **Locator health** (success rate, last failure) is stored in SQLite and surfaces unstable elements (R16.4).
- Fragile locators (generated class names, index-based XPath, long CSS chains) are flagged in the editor (R4.7).

## Consequences

- Positive: tests survive cosmetic changes; the repository fixes a change in one place (R4.6); apps without test ids still get role, label, and text locators (R18.2).
- Fallback attempts add time when the primary is stale; the per-step budget (R12.4) is measured with a healthy primary, and fallback time is reported separately.
- Fase 1B ships the ranked list and failure messages naming each tried locator; Fase 3 adds healing on top, with no file format change because the locator list already exists.
- A fallback that passes may match the wrong element; hence the user confirmation and the visible "healed" mark.
- Similarity scoring is heuristic and will mispropose; the confidence score and no-auto-apply rule limit the harm.

## Alternatives considered

- **Single selector per step**: simplest, but every UI change means editing steps by hand.
- **Silent auto-repair**: hides regressions and changes files without consent; rejected by D5.
- **ML or model-based healing**: non-deterministic, needs a model or network; rejected by D8 and D12.
- **Visual (image) locators**: brittle across scaling and themes, and visual-AI services are out of scope (D12).
- **Fixed locator order**: reference apps differ; ranking is configurable (R4.4).
