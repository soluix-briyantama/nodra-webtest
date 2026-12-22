# noj-test documentation

Nodra - NOJ Test (code name `noj-test`) is a light, offline desktop tool to record, edit, and run browser UI tests. It replaces the everyday use of Selenium and Katalon Studio for QA engineers, with an install under 30 MB and no bundled browser. These docs are the Phase 1 (Inception) set and mirror the layout of the Nodra docs.

**Status of this set:** Implemented through Fase 4 (E00–E16) on `main`. See [implementation-plan](planning/implementation-plan.md) for phase checklists and recorded owner decisions.

## Reading order

1. [Project overview](product/project-overview.md): why, who, scope by Fase.
2. [Requirements](product/requirements.md), then [Requirements analysis](product/requirements-analysis.md).
3. [System architecture](architecture/system-architecture.md), [Clean architecture](architecture/clean-architecture.md), [Domain model](architecture/domain-model.md).
4. [Tech stack](architecture/tech-stack.md) and the [ADR index](architecture/adr/README.md).
5. [Coding standards](engineering/coding-standards.md), [testing](engineering/testing-strategy.md), [security](engineering/security-standards.md), [database](engineering/database-standards.md).
6. [UI guidelines](design/ui-guidelines.md), [design system](design/design-system.md).
7. [Epic breakdown](planning/epic-breakdown.md), [roadmap](planning/implementation-roadmap.md), [risk register](planning/risk-register.md).

## Index

| Area | Doc | Purpose |
|---|---|---|
| Product | [project-overview](product/project-overview.md) | Problem, users, objectives, scope, exclusions |
| Product | [brd](product/brd.md), [prd](product/prd.md) | Business case and product summary (cite requirements by ID) |
| Product | [requirements](product/requirements.md) | Decisions D1-D12 and requirements R1-R18 with SHALL criteria (only place criteria text lives) |
| Product | [requirements-analysis](product/requirements-analysis.md) | FR and NFR tables, boundaries, assumptions, open questions |
| Architecture | [nodra-desktop-architecture](architecture/nodra-desktop-architecture.md) | Umbrella NODRA desktop architecture proposal (NODRA API + NODRA Automate) |
| Architecture | [system-architecture](architecture/system-architecture.md) | Containers, modules, run sequence, extension points |
| Architecture | [clean-architecture](architecture/clean-architecture.md) | Crates as layers, import rules, ports |
| Architecture | [domain-model](architecture/domain-model.md) | Entities, invariants, file and SQLite shapes |
| Architecture | [trd](architecture/trd.md) | Technical requirements index and budgets |
| Architecture | [tech-stack](architecture/tech-stack.md) | Choices, versions policy, rejected alternatives, budgets |
| Architecture | [adr/](architecture/adr/README.md) | ADR 0001-0017 |
| Engineering | [testing-guide](engineering/testing-guide.md) | Contributor how-to for tests |
| Engineering | [coding-standards](engineering/coding-standards.md), [testing-strategy](engineering/testing-strategy.md), [security-standards](engineering/security-standards.md), [database-standards](engineering/database-standards.md) | Conventions and gates |
| Engineering | [release-guide](engineering/release-guide.md), [platforms](engineering/platforms.md) | How to ship a release; per-OS status |
| Product | [privacy](product/privacy.md) | What the app sends over the network and what never leaves |
| Design | [brand-guidelines](brand-guidelines.md) | Canonical Canopy-N Node mark, palette, typography, and logo suite |
| Design | [ui-guidelines](design/ui-guidelines.md) | Layout, flows, accessibility, microcopy |
| Design | [design-system](design/design-system.md) | Tokens, files, component inventory, hand-off to /ui |
| Design | [app-flow](design/app-flow.md) | Screen map and navigation flows |
| Planning | [implementation-plan](planning/implementation-plan.md) | Working order and per-phase checklist |
| Planning | [epic-breakdown](planning/epic-breakdown.md), [implementation-roadmap](planning/implementation-roadmap.md), [risk-register](planning/risk-register.md) | Epics, Fase gates, risks |
| Planning | [import-export-migration](planning/import-export-migration.md) | Proposed two-way Katalon/Selenium migration |
| Planning | [e00-signoff](planning/e00-signoff.md), [e00-budget-results](planning/e00-budget-results.md), [e00-cdp-spike](planning/e00-cdp-spike.md), [e00-injection-spike](planning/e00-injection-spike.md) | Fase 0 sign-off, R12 measurements, spike write-ups |
| User guide | [captcha-routes](user-guide/captcha-routes.md), [import-export](user-guide/import-export.md) | Supported captcha/MFA routes (R18.10) and `.side`/Katalon/snippet/zip import-export |
