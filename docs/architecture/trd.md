# Technical Requirements Document (TRD)

> **Status:** Diusulkan 2026-12-16. Indeks persyaratan teknis; detailnya ada di dokumen yang ditautkan dan tidak diulang di sini. Anggaran performa berstatus *(proposal)* hingga Fase 0 (D11).

## 1. Cakupan teknis

Satu engine Rust, dua akar distribusi (GUI Tauri, CLI headless), satu adapter browser CDP di Fase 1A, adapter WebDriver di Fase 3. Lihat [arsitektur sistem](system-architecture.md) dan [clean architecture](clean-architecture.md).

## 2. Stack

| Area | Pilihan | Referensi |
|---|---|---|
| Shell | Tauri 2, OS WebView | [tech-stack](tech-stack.md) TS-§2 |
| UI | Svelte 5, TypeScript, Vite | TS-§3 |
| Core | Rust, tokio | TS-§4 |
| Browser | CDP client sendiri (`tokio-tungstenite`); `thirtyfour` untuk Fase 3 | [ADR-0003](adr/0003-no-bundled-browser-cdp-first.md), [ADR-0004](adr/0004-driver-port-cdp-and-webdriver.md) |
| Penyimpanan | Workspace YAML + SQLite (`rusqlite`) | [ADR-0005](adr/0005-text-workspace-and-sqlite-split.md) |
| Secret | `keyring` | TS-§9 |
| Script | `rquickjs`, Fase 4 | TS-§8 |

## 3. Persyaratan teknis

| ID | Persyaratan | Sumber |
|---|---|---|
| TR-1 | Crate mengikuti tabel impor; tidak ada siklus; adapter tidak pernah mengimpor satu sama lain | CA-§2, CA-§8 |
| TR-2 | `noj-cli` dan seluruh library crate tidak pernah bergantung pada Tauri | CA-§5 |
| TR-3 | Setiap panggilan driver punya deadline dan cancellation token; stop mengakhiri sesi dalam 2 s | R5.4, R5.7 |
| TR-4 | Browser berjalan di direktori user data sementara milik noj-test, hanya debug port loopback | R6.2, system-architecture §7 |
| TR-5 | Recorder diinjeksi lewat CDP di isolated world; payload bridge dibatasi ukurannya, divalidasi skemanya, tidak pernah dievaluasi | D6, [security-standards](../engineering/security-standards.md) |
| TR-6 | File workspace ditulis secara atomik, urutan key stabil, `schemaVersion` | R1.3, [database-standards](../engineering/database-standards.md) |
| TR-7 | SQLite: satu writer thread per workspace, WAL; hasil bersifat append-only | system-architecture §4 |
| TR-8 | Tipe IPC dibuat dari DTO Rust; CI gagal jika terjadi drift; error berbentuk `IpcError{code,message,details}` | system-architecture §4, §8 |
| TR-9 | Secret di-mask sebelum masuk IPC, store, report, artifact | R7.5, R9.6 |
| TR-10 | Tidak ada binary browser atau driver yang di-bundle atau diunduh untuk Chromium | D1 |
| TR-11 | Tidak ada trafik keluar selain trafik test dan pemeriksaan update opt-in | D8, R17 |
| TR-12 | Titik ekstensi berupa registrasi saat kompilasi; tidak ada plugin dinamis | system-architecture §10, D12 |

## 4. Anggaran performa *(proposal)*

| Anggaran | Target | Req |
|---|---|---|
| Installer | <= 15 MB | R12.1 |
| Cold start | < 2 s | R12.2 |
| Memori idle (workspace 500 test) | <= 150 MB | R12.3 |
| Overhead engine per step | <= 20 ms p95 | R12.4 |
| Buka workspace / keystroke pada 1.000 step | < 1 s / p95 < 100 ms | R12.5 |
| Estimasi memori per instance paralel | 400 MB masing-masing | system-architecture §6.5 |

Mesin referensi: 4 core, RAM 8 GB, SSD, Windows 11.

## 5. Platform

Windows 10 22H2+ dan 11 jadi prioritas; WebView2 runtime wajib (RSK-03). macOS dan Linux menyusul (NFR-9).

## 6. Keamanan

Model ancaman dan kumpulan aturan: [security-standards](../engineering/security-standards.md). Poin utama: file capability Tauri hanya mengizinkan perintah yang terdaftar dari main window; UI tidak punya izin filesystem, shell, atau network.

## 7. Gerbang kualitas

[Strategi testing](../engineering/testing-strategy.md) dan [panduan testing](../engineering/testing-guide.md); pemeriksaan CI di CA-§8 (graf crate, `cargo tree`, `cargo deny`, clippy `disallowed-*`).

## 8. Keputusan teknis yang belum final

CA-§10: home dari `ChainSecretStore`, driver dyn vs generic, generator tipe IPC, rename crate (OP-1).
