# Alur Aplikasi

> **Status:** Diusulkan 2026-12-16. Peta layar dan navigasi. Tata letak, komponen, aksesibilitas dan microcopy ada di [ui-guidelines](ui-guidelines.md); file ini tidak mengulanginya. Mockup: `.opendesign/testlite-ui/` (`welcome`, `index`, `recording`, `result-passed`, mode gelap dan terang). Data mockup bersifat fiktif.

## 1. Penggunaan pertama

```mermaid
flowchart LR
  A[Launch] --> B[Welcome: browser check]
  B -->|Create workspace| C[Pick folder]
  B -->|Open workspace| W
  C --> D[Empty workspace]
  D -->|Record a test| E[Record: start URL]
  D -->|New empty test| W[Workspace]
  E --> F[Recording]
  F -->|Stop and name| G[Save test]
  G --> H[Run]
  H --> I[Result]
```

Target waktu hingga test hijau: <= 5 menit *(proposal)*. Fase 1A tidak memiliki recorder, sehingga `New empty test` menjadi aksi utama di fase tersebut.

## 2. Inventaris layar

| Layar | Tujuan | Mockup | Masuk dari | Keluar ke |
|---|---|---|---|---|
| Welcome | Browser yang terdeteksi, buat/buka workspace, daftar terbaru | `welcome.html` | Launch, tanpa workspace | Workspace, Create |
| Create workspace | Folder + nama, membuat struktur R1.1 | tidak digambar | Welcome | Empty workspace |
| Empty workspace | Tiga area kosong dengan satu aksi utama per area | `empty-workspace.html` | Create workspace | Workspace (editor), Recording |
| Workspace (editor) | Sidebar, toolbar, tabel step, detail step, panel samping | `index.html` | Open, save | Recording, Run, History |
| Recording | Daftar step langsung, banner, prompt secret | `recording.html` | Toolbar Record | Dialog Save test |
| Dialog Save test | Dialog modal untuk menyimpan test hasil rekaman | `save-test-dialog.html` | Recording (stop) | Workspace (editor) |
| Run in progress | Step menyala, Pause/Stop | `paused-run.html` | Toolbar Run | Result |
| Result: passed | Ringkasan, status per step, catatan healed | `result-passed.html` | Akhir run | Add assertion, Run again |
| Result: failed | Step gagal terpilih, screenshot, error, daftar locator | `paused-run.html`, `index.html` (step 4 gagal) | Akhir run | Fix step, Resume |
| History | Daftar dan detail run sebelumnya | hanya entri sidebar | Sidebar | Result |
| Healing review | Tinjau kandidat locator hasil healing, terima atau tolak (Fase 3) | `healing-review.html` | Result (ada step healed) | Workspace (editor) |
| Settings | Profil, retensi, pengecekan update (opt-in) | tidak digambar | Menu | Back |

## 3. Alur inti

### 3.1 Record
Toolbar `Record` → dialog (profil, start URL) → browser terbuka, aplikasi menampilkan step langsung dan banner → field password menghasilkan prompt `{{password}}` (`Bind secret`) → `Stop and name` → draf sudah ada di SQLite → `Save test` menulis file ([system-architecture](../architecture/system-architecture.md) §5).

### 3.2 Run dan memperbaiki kegagalan
```mermaid
flowchart TD
  R[Run] --> S{Step ok?}
  S -->|yes| N[Next step] --> S
  S -->|no| F[Failure evidence: screenshot, DOM, console]
  F --> P[Pause on failure]
  P -->|Edit locator| E[Test locator, Promote locator]
  E -->|Resume from here| S
  P -->|Stop| X[Run finished: failed]
  N -->|last step| Z[Run finished: passed]
```
Stop selalu menutup browser dalam 2 s (R5.4). Step yang healed ditandai dan didaftar; file hanya berubah setelah pengguna menerima (R16).

### 3.3 Perubahan file eksternal
Banner di atas editor: `Reload` atau `Keep my edits`. Edit yang belum disimpan tidak pernah ditimpa (R1.5).

### 3.4 Jalur CLI
`testlite run <selection>` menjalankan engine yang sama, mencetak progres, keluar dengan 0 / 1 / 2 / 3 (R11.3). Hasil sama dengan run GUI (D7).

## 4. Model state toolbar

| State | Run | Stop | Record |
|---|---|---|---|
| idle | enabled | disabled | enabled |
| recording | disabled | stop recording | disabled |
| running | disabled | enabled | disabled |
| paused | resume | enabled | disabled |
| finished | run again | disabled | enabled |

State selalu berupa teks plus ikon, tidak pernah warna saja.

## 5. Aturan navigasi

- Jenis sidebar: Tests, Elements, Suites, Environments, Data, History.
- Browser yang dikontrol adalah jendela terpisah; aplikasi tidak pernah menyematkannya.
- Modal hanya untuk konfirmasi yang destruktif atau mengubah file; yang lain inline.
- Empty state menjelaskan tujuan area dan memberi satu aksi utama.
- `Ctrl+K` command palette mendaftar aksi beserta binding-nya *(proposal)*.

## 6. Belum didesain

Dialog create-workspace, run-in-progress, settings, suites dan reports (Fase 2), healing review (Fase 3). Gambar saat fasenya dimulai.
