# Panduan Pengujian

> **Status:** Diusulkan 2026-12-16. Panduan praktis untuk kontributor. Layer, anggaran, dan gate didefinisikan di [testing-strategy](testing-strategy.md); panduan ini tidak mendefinisikan ulang. Nama tool adalah *(proposal)* sampai epic pemilik menetapkannya.

## 1. Aturan praktis

Uji pada layer terendah yang bisa gagal karena alasan yang sedang diuji. Semantik step masuk ke L2 pada `FakeDriver`, bukan di browser. Tidak ada test yang memakai jaringan, profil pengguna asli, secret asli, atau reference app (kecuali L6 di reference machine).

## 2. Layer mana untuk perubahan saya?

| Yang Anda ubah | Tulis | Layer |
|---|---|---|
| Domain type, validasi, resolusi variabel, ranking locator | Unit atau `proptest` | L1 |
| Baca/tulis file workspace, migrasi | Round-trip + test interupsi, temp folder | L1 |
| Run loop, auto-wait, retry, cancel, healing, logika widget | Behavior test dengan `FakeDriver`, `ManualClock` | L2 |
| CDP client, launch, injection, recorder bridge | Integration di headless Chrome dan Edge | L3 |
| Dukungan widget (grid, date picker, overlay) | Halaman di `fixtures/site/` + fixture suite | L4 |
| View Svelte, perintah IPC, flag atau exit code CLI | Component / command smoke / CLI black-box | L5 |
| Path yang sensitif performa | Bench dengan angka | L7 |
| Bug ditemukan di L4 atau L6 | Regression test di layer terendah yang bisa mereproduksinya | L1-L3 |

## 3. Menjalankan test secara lokal

| Tujuan | Perintah |
|---|---|
| Format dan lint | `cargo fmt --check` ; `cargo clippy --all-targets --locked` |
| Rust L1+L2 | `cargo test --workspace --locked` |
| Satu crate | `cargo test -p noj-engine --locked` |
| Kebijakan dependency | `cargo deny check` |
| UI unit | `npm ci` lalu `npm test` di `ui/` |
| Fixture site | `npm ci` di `fixtures/site/`, lalu serve secara lokal untuk L4 |
| CLI tanpa Tauri | `cargo tree -p noj-cli -e normal,build --prefix none` tidak boleh memuat `tauri`, `wry`, `tao`, `webview2`, `webkit2gtk` |

Perintah adalah bentuk standar Cargo dan npm yang dipakai job CI `fast` ([testing-strategy](testing-strategy.md) §12); repo belum punya kode, jadi nama script bisa berubah setelah workspace ada.

## 4. Menulis test yang baik

1. Beri nama perilaku: `stop_ends_session_within_two_seconds`, bukan `test_stop`.
2. Susun dengan fake dari `EnginePorts`: `FakeDriver`, `ManualClock`, `MemoryStore`, `MemoryFileSystem`, `MemorySecretStore` ([clean architecture](../architecture/clean-architecture.md) CA-§4).
3. Gunakan virtual time yang dijeda di L2; tunggu kondisi dengan timeout yang longgar di L3/L4. Tidak ada fixed sleep tanpa komentar yang menyebut alasannya.
4. Satu browser dan satu temp profile per test atau worker; tanpa shared state.
5. Assert pada hasil (status step, error code, byte file), bukan pada internal atau jumlah pemanggilan.
6. Secret: assert bahwa bentuk ter-mask muncul dan nilai mentahnya tidak pernah muncul, di event, laporan, artifact, dan file (R7.5, R9.6).

## 5. Kasus wajib per area

| Area | Kasus |
|---|---|
| Workspace | `schemaVersion` yang lebih baru dibuka read-only; perubahan eksternal meminta reload dan tidak pernah menimpa edit yang belum disimpan; atomic write bertahan dari interupsi (R1) |
| Editor | Pemanggilan sirkular ditolak saat simpan; setiap drag punya perintah move up/down (R2.4, R2.7) |
| Engine | Auto-wait memastikan attached, visible, enabled, stable; panggilan yang hang dibatalkan pada deadline dan run ditandai error; stop dalam 2 s (R5.4, R5.7) |
| Driver | Conformance suite: kasus yang sama untuk `CdpDriver` dan `WebDriverDriver`, dibatasi capability |
| Recorder | Pengetikan digabung menjadi satu step; password tidak pernah dibaca, placeholder secret dihasilkan; iframe menghasilkan `switch frame`; tab baru menghasilkan `switch tab` (R3) |
| Process | Tidak ada browser yatim setelah end, cancel, keluar aplikasi (R6.4); langkah CI gagal jika masih ada yang hidup |
| CLI | Exit code 0 lulus, 1 gagal, 2 usage atau workspace, 3 infrastruktur (R11.3) |
| Parity | Test yang sama, hasil step yang sama dari jalur engine GUI dan CLI (R11.2) |

## 6. Flaky test

Tidak ada retry otomatis sampai hijau. Test yang gagal 2 dari 20 run nightly tanpa perubahan kode masuk daftar `quarantine` dengan pemilik dan batas 14 hari *(proposal)*. Perlakukan dulu sebagai bug di auto-wait (D10) atau adapter; menambah sleep bukan perbaikan.

## 7. Pemeriksaan aksesibilitas dan performa

- A11y (NFR-8): baseline pemindaian otomatis di 1A; pass hanya-keyboard pada tabel step, dialog, toast, banner sesuai [ui-guidelines](../design/ui-guidelines.md) §2.
- Anggaran (R12): bench di reference machine (4 core, 8 GB, SSD, Windows 11); angka yang meleset dicatat beserta keputusannya, tidak pernah dilonggarkan diam-diam.

## 8. Checklist gate fase

Sebelum menutup fase, pastikan baris fasenya di [testing-strategy](testing-strategy.md) §13 lulus: test ada dan hijau di Windows, Ubuntu, macOS untuk L1-L5, plus suite khusus fase di sana.

## 9. Ringkasan CI

| Job | Kapan | Isi |
|---|---|---|
| `fast` | Setiap push / PR | fmt, clippy, deny, L1, L2, UI unit, `npm audit` |
| `browser` | Setiap push / PR | L3, smoke L4, CLI black-box |
| `nightly` | Jadwal | L4 penuh, parity, regresi bench, a11y, pemeriksaan SBOM |
| `release` | Tag | Installer, signing, SBOM, gate ukuran |
| `reference` | Reference machine | Dogfood L6, angka absolut R12 |
