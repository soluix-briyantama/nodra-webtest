# Product Requirements Document (PRD)

> **Status:** Diusulkan 2026-12-16. PRD ini merangkum produk. Kriteria normatif (teks SHALL) hanya ada di [requirements.md](requirements.md); file ini mengutipnya berdasarkan ID dan tidak mengulanginya. Detail UI: [ui-guidelines](../design/ui-guidelines.md), layar: [app-flow](../design/app-flow.md).

## 1. Produk

Testlite (nama sementara, OP-1) adalah aplikasi desktop plus CLI tanpa antarmuka untuk merekam, mengedit, dan menjalankan tes UI browser. Offline, tanpa akun, tanpa browser bawaan, di bawah 15 MB *(proposal)*.

## 2. Pengguna dan pekerjaan

| Pengguna | Pekerjaan yang harus diselesaikan |
|---|---|
| QA engineer | Merekam alur sekali, memperbaiki satu langkah, memutar ulang tanpa menulis kode atau sleep |
| Developer | Menjalankan tes yang sama di CI dan menambahkan langkah scripted bila perlu |
| QA lead | Menyimpan suite di Git, membaca laporan kegagalan yang jelas |

## 3. Prinsip produk

1. Tugas dulu: tabel langkah menguasai layar.
2. File biasa adalah sumber kebenaran (D3).
3. Satu engine di balik GUI dan CLI (D7).
4. Setiap state ditampilkan dengan teks dan ikon, tidak hanya warna.
5. Secret tidak pernah masuk ke file (R1.6, R7.5).

## 4. Peta fitur

| Area | Fitur | Req | Fase |
|---|---|---|---|
| Workspace | Buat/buka folder, simpan atomik, read-only pada schema yang lebih baru, muat ulang saat ada perubahan eksternal | R1 | 1A |
| Editor | Tabel langkah, undo/redo, pindah naik/turun, validasi, call-test | R2 | 1A |
| Run | Auto-wait, assertion, berhenti dalam 2 s, screenshot dan DOM saat gagal | R5, R8 | 1A |
| Browser | Deteksi Chrome/Edge, profil, tanpa proses orphan | R6 | 1A |
| Recorder | Rekam dengan injection, pengetikan digabung, password sebagai secret | R3 | 1B |
| Elemen | Locator berperingkat, jumlah kecocokan, repository | R4 | 1B |
| Bantuan authoring | Pilih elemen, uji locator, coba langkah, jeda dan perbaiki | R15 | 1B |
| Widget | ag-grid, date picker, overlay | R18.1-R18.5 | 1B |
| Variabel | Environment, baris data-driven, secret | R7 | 1A-2 |
| Otomasi | Suite, worker paralel, CLI, laporan HTML/JUnit/JSON | R9-R11 | 2 |
| Ketahanan | Healing dengan konfirmasi, Firefox, impor (.side, Katalon) | R6.5, R13, R16 | 3 |
| Scripting | Langkah sandbox QuickJS | R14 | 4 |

## 5. Alur pengguna utama

| Alur | Titik masuk | Keberhasilan |
|---|---|---|
| Jalankan pertama kali | Buka aplikasi | Tes hasil rekaman berwarna hijau dalam <= 5 menit ([flow](../design/app-flow.md#1-first-run)) |
| Perbaiki langkah yang gagal | Run gagal | Locator dipromosikan, run dilanjutkan dari langkah itu (R15.5) |
| Run di CI | `testlite run` | Exit code 0 / 1 / 2 / 3 (R11.3) |
| Bagikan tes | Git push | Diff hanya menampilkan perubahan langkah (D3) |

## 6. Kebutuhan non-fungsional (ringkasan)

Bobot (NFR-2), offline (NFR-3), keandalan (NFR-4), integritas data (NFR-5), paritas (NFR-6), keamanan (NFR-7), aksesibilitas WCAG 2.2 AA (NFR-8), platform (NFR-9), extensibility (NFR-10). Definisi: [requirements.md](requirements.md).

## 7. Metrik keberhasilan

Sama dengan BO-1..BO-6 di [BRD](brd.md). Instrumentasi hanya lokal; tidak ada telemetry (D8), sehingga BO-1 dan BO-5 diukur dalam sesi usability dan dogfood suite.

## 8. Di luar cakupan

Daftar D12. Juga tidak masuk Fase 1A: recorder, element repository, secrets binding, suite, CLI.

## 9. Poin terbuka

OP-1..OP-9 di [requirements-analysis](requirements-analysis.md). Yang memblokir rilis 1A: OP-1, OP-3.

## 10. Rencana rilis

Fase 0 → 1A → 1B → 2 → 3 → 4. Exit gate: [roadmap](../planning/implementation-roadmap.md).
