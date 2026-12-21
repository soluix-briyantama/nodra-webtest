# Project overview

noj-test is a desktop (and headless CLI) tool to record, edit, and run browser UI tests. Requirement IDs (`R1`, `D3`, `NFR-2`, `OP-4`) are defined in [requirements.md](requirements.md).

## Problem

Selenium needs code, a driver binary that must match the browser version, and wait logic that testers write by hand. Katalon Studio removes much of that but is heavy (Eclipse/Java based, large install, high memory, slow start on a laptop) and tied to accounts and licensing tiers. QA engineers on ordinary laptops want to record a flow, fix a step, and run it, without installing a runtime stack.

Our own web apps show the need: the CRM Portal (React, reCAPTCHA login), the BCAF Sales Incentive and PMSD apps (Angular, ag-grid, date pickers) have no automated UI tests; the BCAF UAT round of 2026-11 was a manual checklist of 15 menu, label, message, and length checks (R18).

## Three capabilities

1. **Record and play** (R3, R5, D6, D10): record clicks, typing, and navigation in the user's own Chrome or Edge, get readable steps, replay with automatic waiting so no manual sleeps are needed.
2. **Stable element targeting** (R4, R16, D5): each element keeps several locators ranked by stability; when one breaks the next is tried and a repair is suggested for the user to confirm. Works on apps that have no `data-testid`.
3. **Light by design** (R12, D1, D9): reuse the installed browser, no JVM, no bundled Chromium, no driver version matching; installer and memory budgets are explicit requirements.

Beyond these: test suites, variables and data-driven runs, assertions, reports (HTML, JUnit), a CLI for CI that runs the same engine as the GUI (D7), widget adapters for ag-grid and date pickers (R18), and optional JavaScript steps (R14).

## Target users

Primary: QA engineers who do not want to write code. Secondary: developers who want scripted steps and CI. Initial scale: individual and small-team use; no login, no accounts (D8).

## Business objectives

- A first recorded test runs within 5 minutes of install, with no setup beyond having Chrome or Edge.
- Installer <= 15 MB and idle memory <= 150 MB excluding the browser (R12; proposals, D11).
- Test files diff cleanly in Git so teams share suites without a server (D3).
- CI result equals desktop result because one engine runs both (D7, R11).
- The reference suites for the CRM Portal and the BCAF apps pass at least 95 percent over 20 runs (R18.12).

## Scope by Fase

| Fase | Theme | Requirements |
|---|---|---|
| 0 | Prototype sign-off: browser launch over CDP, injected recorder, budgets | R12.8, R3.1 (spike), R5.1 (spike) |
| 1A | Foundation: workspace, step editor, run with auto-wait, results | R1, R2, R5, R6 (except R6.5), R7.1, R7.2, R7.7, R8 (except R8.6), R9.1-R9.4 (retention setting in 2), R12, R17 |
| 1B | Recorder, element repository, secrets, widget adapters | R3, R4, R7.5, R15, R18.1-R18.5 |
| 2 | Automation: environments, data-driven, suites, CLI, reports, files, login reuse | R7.3, R7.4, R7.6, R9.4 (retention), R9.5-R9.8, R10, R11, R12.6, R18.6-R18.9 |
| 3 | Resilience and reach: healing, Firefox via WebDriver, import, captcha routes | R6.5, R8.6, R13, R16, R18.10-R18.11 |
| 4 | Scripting | R14 |

R18.12-R18.13 apply from Fase 2 onward. Boundaries are proposals (OP-2). Order and exit criteria: [roadmap](../planning/implementation-roadmap.md).

## Permanently out of scope (D12)

Cloud grid or hosted execution, accounts, real-time collaboration, mobile-native app testing, visual-AI comparison services, load and performance testing, a plugin marketplace, bundling a browser, solving or evading captchas.

## Name

"noj-test" is a placeholder (OP-1). Internal crates use the `noj-*` prefix and are renamed with the product.
