# Business Requirements Document (BRD)

> **Status:** Diusulkan 2026-12-16. Sumber: [ikhtisar proyek](project-overview.md), [persyaratan](requirements.md) (D1-D12, NFR-1..10, OP-1..9). Angka yang ditandai *(proposal)* divalidasi di Fase 0 (D11). Tidak ada angka biaya, pendapatan, atau jumlah SDM di dokumen sumber, sehingga tidak dicantumkan di sini.

## 1. Tujuan

Memberi QA engineer alat yang ringan dan offline untuk merekam, menyunting, dan menjalankan tes UI browser, menggantikan penggunaan Selenium dan Katalon Studio sehari-hari di laptop biasa.

## 2. Masalah bisnis

| Masalah | Bukti di dokumen sumber |
|---|---|
| Selenium membutuhkan kode, binary driver yang cocok versinya, dan wait yang ditulis manual | Ikhtisar proyek, Masalah |
| Katalon Studio berat (Eclipse/Java), lambat start, dan terikat akun serta tingkat lisensi | Ikhtisar proyek, Masalah |
| Aplikasi web milik sendiri tidak punya tes UI otomatis; UAT BCAF 2026-11 adalah checklist manual berisi 15 pemeriksaan menu, label, pesan, dan panjang | Ikhtisar proyek, Masalah; R18 |

## 3. Tujuan bisnis dan ukuran keberhasilan

| # | Tujuan | Ukuran | Sumber |
|---|---|---|---|
| BO-1 | Nilai pertama cepat | Tes pertama yang direkam berjalan dalam 5 menit setelah instalasi, hanya dengan Chrome atau Edge terpasang | Tujuan di ikhtisar |
| BO-2 | Jejak ringan | Installer <= 15 MB, memori idle <= 150 MB tanpa browser *(proposal)* | R12, D9 |
| BO-3 | Berbagi tim tanpa server | File tes dapat di-diff dengan bersih di Git | D3 |
| BO-4 | CI yang dapat dipercaya | Tes yang sama memberi hasil yang sama di GUI dan CLI | D7, R11.2 |
| BO-5 | Cakupan aplikasi nyata | Suite referensi (CRM Portal, BCAF Sales Incentive, PMSD) lulus >= 95% dalam 20 kali run | R18.12 |
| BO-6 | Nol kebocoran data | Tidak ada akun, tidak ada telemetri, tidak ada secret di file | D8, R1.6, R7.5 |

## 4. Pemangku kepentingan

| Pemangku kepentingan | Kepentingan | Kebutuhan |
|---|---|---|
| QA engineer (utama) | Menulis dan menjalankan tes tanpa kode | Recorder, tabel langkah, kegagalan yang mudah dibaca |
| Developer (sekunder) | Run CI, langkah yang di-script | CLI, exit code, laporan |
| Product owner | Lingkup dan anggaran | Gerbang Fase, sign-off (OP-2) |
| Tim aplikasi referensi (CRM Portal, BCAF) | Lingkungan tes dan `data-testid` opsional | Keputusan OP-7, OP-8, OP-9 |

## 5. Lingkup

Dalam lingkup: sampai Fase 0, 1A, 1B, 2, 3, 4 sesuai [roadmap](../planning/implementation-roadmap.md). Di luar lingkup secara permanen: D12 (grid cloud, akun, kolaborasi real-time, mobile-native, layanan visual-AI, load testing, marketplace plugin, browser bawaan, captcha solving).

## 6. Batasan dan asumsi

- Stack dikunci oleh product owner: Tauri 2, Svelte 5, Rust, SQLite ([ADR-0002](../architecture/adr/0002-tauri-svelte-rust-stack.md)).
- Windows 10 22H2+ dan 11 terlebih dahulu; macOS dan Linux kemudian (NFR-9).
- Asumsi: pengguna sudah memiliki Chrome atau Edge (D1). Tanpa salah satunya, aplikasi menampilkan tautan instalasi dan tidak mengunduh apa pun (R6.6).
- Asumsi: lingkungan referensi dan akun tes akan disediakan (OP-7).

## 7. Risiko bisnis

Risiko utama dari [risk register](../planning/risk-register.md): drift CDP (RSK-01), WebView2 tidak ada di Windows 10 (RSK-03), captcha di CRM Portal (RSK-05, tidak pernah dilewati), anggaran meleset (RSK-09), kebocoran secret (RSK-14).

## 8. Keputusan bisnis yang terbuka

| ID | Keputusan | Dibutuhkan pada |
|---|---|---|
| OP-1 | Nama produk dan clearance merek dagang | Rilis Fase 1A |
| OP-3 | Model lisensi | Rilis Fase 1A |
| OP-4 | Safari masuk lingkup | Awal Fase 3 |
| OP-5 | Perekaman video: tidak ada atau encoder opsional ringan | Awal Fase 2 |

## 9. Persetujuan

Sign-off Fase 0 (anggaran dan CDP spike tercatat) mendahului design freeze. Nama approver tidak ada di dokumen sumber: diisi oleh product owner.
