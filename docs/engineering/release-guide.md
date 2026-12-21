# Release guide

How to ship a Nodra - NOJ (No Overthinking Just) Test release, and how to verify what shipped. The pipeline is `.github/workflows/release.yml`; per-commit checks stay in `ci.yml`.

## 1. Prerequisites (one-time, repository secrets)

| Secret | Purpose | Required? |
|---|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | minisign private key that signs the updater artifacts (`latest.json` + `.sig`). The matching public key is committed in `src-tauri/tauri.conf.json` under `plugins.updater.pubkey` | yes, or update checks will never find a signed release |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | key password | only if the key has one (this key has none) |
| `WINDOWS_CERT_PFX` | base64 of the Authenticode `.pfx` | optional; the signing step logs `signing skipped: no certificate (OP-3 accepted)` when unset |
| `WINDOWS_CERT_PASSWORD` | password of that `.pfx` | with the above |

Generate a new updater keypair only if the old one is lost: `cargo tauri signer generate -w <path>`, put the `.pub` contents into `plugins.updater.pubkey`, store the private key as the secret. Never commit the private key.

## 2. Tag and build

1. Bump `version` in `tauri.conf.json` (and the workspace `version` in `Cargo.toml` if they are kept in step); the workflow fails if the tag is not `v<noj-test crate version>`.
2. `git tag v0.1.1 && git push origin v0.1.1`.
3. The `windows` job builds the NSIS per-user installer (with updater artifacts), the portable zip, both size-gated at 15 MB (R12.1), runs the network-surface audit, generates SBOMs, and publishes a **draft** GitHub release with:
   - `Nodra-NOJ-Test_<ver>_x64-setup.exe` (bundles `noj-cli.exe` and registers install dir on user `PATH`)
   - `Nodra-NOJ-Test_<ver>_x64_portable.zip`
   - `noj-cli_<ver>_x64.zip` (standalone headless CLI)
   - `nodra-webtest-skill_<ver>.zip`
   - `latest.json` and the `*.sig` updater files
   - `*.cdx.json` SBOMs (Rust + UI)
4. The `macos` and `linux` jobs build `Nodra-NOJ-Test_<ver>_aarch64.dmg` and `Nodra-NOJ-Test_<ver>_amd64.deb` / `Nodra-NOJ-Test_<ver>_amd64.AppImage` as workflow artifacts, and the `attach-unix` job attaches them to the draft GitHub release (build-only, unsigned / unnotarized; see [platforms](platforms.md)).

Review, then publish the draft release. Update endpoints read `releases/latest/download/latest.json`, so only a *published* release is installable by clients.

## 3. Verify the artifacts

Signature of the update package (the app checks this itself before installing; `cargo tauri signer` has no verify subcommand). With the `minisign` CLI and the public key from `tauri.conf.json`:

```powershell
minisign -Vm <file> -p <pubkey-file> -x <file>.sig
```

Authenticode on the installer and the portable exe (skipped when no certificate is configured):

```powershell
signtool verify /pa Nodra-NOJ-Test_<ver>_x64-setup.exe
signtool verify /pa noj-test.exe   # inside the portable zip
```

SBOM: open the release asset `*.cdx.json` (CycloneDX JSON) and diff it against the previous release, or load it in a dependency-audit tool. `cargo cyclonedx` output covers the Rust crates; `ui-sbom.json` covers the npm tree.

Updater end-to-end: install the previous version, run it, Settings/Home → enable "Check for updates automatically" → the new version appears; confirm the dialog → it downloads, verifies the signature, installs, and restarts. A tampered or unsigned `latest.json` entry must fail with an update error and leave the installed version untouched (SEC-89).

## 4. Manual QA before publishing

- Installer is per-user (no UAC) and writes to `%LOCALAPPDATA%`.
- Portable zip runs from an unpacked folder without touching the registry.
- Update check with the setting off makes no network request (`Get-NetTCPConnection -OwningProcess <pid>` shows no non-loopback remote address).

## 5. Not yet in place (owner calls)

Real code-signing certificate, macOS notarization, and a public release channel (the repository is private today, so unauthenticated update checks 404 — ADR-0016).
