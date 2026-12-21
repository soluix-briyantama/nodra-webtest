# E14 decisions and open points

Date: 2026-01-19. Closes the E14 open points OP-1 and OP-3 (R17.5).

## OP-1 — product name

Chosen display name: **Nodra - NOJ (No Overthinking Just) Test** *(Amended 2026-12-21 for v0.1.2: shortened to **Nodra - NOJ Test** to prevent desktop shortcut and titlebar truncation).* File names use `Nodra-NOJ-Test` (installer `Nodra-NOJ-Test_<ver>_x64-setup.exe`, portable `Nodra-NOJ-Test_<ver>_x64_portable.zip`).

- Internal package identifiers (renamed from `testlite`/`tl-*` in v0.1.2): crate names (`noj-test`, `noj-*`), workspace manifest (`noj-test.workspace.yml`), env secret prefix (`NOJ_TEST_SECRET_*`), temp profile prefix (`noj-test-profile-*`), and the Tauri `identifier` `ai.soluix.noj-test` (kept stable going forward so `app_data_dir` does not move again). Shipped binaries are named `noj-test` (`noj-test.exe` on Windows) for the GUI and `noj-cli` (`noj-cli.exe` on Windows) for the headless CLI.
- Display text comes from one constant, `ui/src/lib/product.ts`, plus the same literal in `tauri.conf.json` (`productName`, window title) and `ui/index.html`. `ui/src/lib/product.test.ts` fails when they drift. This is the RSK-20 mitigation ("name is read from one constant"): a trademark-driven rename touches one file plus the two config fields.
- Fallback: none needed. `cargo tauri build --bundles nsis` accepts the parentheses in `productName` (Phase 0 build passed), so the name is used verbatim everywhere.
- Trademark/domain clearance (Q-01) remains a before-public-release action for the owner, not a code task.

## OP-3 — licensing and signing

- Licensing: proprietary. No public LICENSE file ships with the app; the workspace `license` field in `Cargo.toml` stays as-is for internal metadata. No third-party license text is bundled in Fase 1A; the SBOM (`*.cdx.json` release assets) is the compliance artifact.
- Code signing: **no certificate yet; accepted for release.** The release workflow's signing step runs only when the `WINDOWS_CERT_PFX`/`WINDOWS_CERT_PASSWORD` secrets exist and logs `signing skipped: no certificate (OP-3 accepted)` otherwise. `signtool` command shape (`/fd SHA256 /tr http://timestamp.digicert.com /td SHA256`) is wired so adding a cert is a secrets-only change.
- Known gap recorded in the workflow: the exe packed inside the NSIS installer is signed at bundle time only if signing moves to `bundle.windows.signCommand`; today the step signs the released installer and the standalone portable exe.
- User-visible effect: unsigned per-user installs trigger the Windows SmartScreen "unknown publisher" warning on first run. Document the warning and the "More info → Run anyway" path in the release notes until a cert exists.
- RSK-18 stays open until a certificate is in place; SBOM generation is in CI, which covers the second half of that risk.

## Updater signing key

The minisign keypair was generated with `cargo tauri signer generate`. The public key is committed in `tauri.conf.json` (`plugins.updater.pubkey`). The private key must be stored as the GitHub secret `TAURI_SIGNING_PRIVATE_KEY` (empty password); it is never committed. Losing it means losing the ability to sign updates (ADR-0016).
