# m5_expert

**M5 - Sistem pakar khusus tanaman**. Milik kelompok 5.

Trait yang diimplementasikan: `RuleEvaluator` (sebagai `Plugin`), `PlantCatalog`, `RuleRepository`.

Rencana lengkap: [`docs/modules/m5-expert.md`](../../docs/modules/m5-expert.md).

## Struktur

- `src/lib.rs` — `BasicRuleEvaluator`: aturan tetap generik (waterlogging/kekeringan), dipakai
  sebagai fallback.
- `src/catalog.rs` — `InMemoryPlantCatalog`: katalog tanaman untuk dashboard pakar (tambah
  tanaman, filter petak berdasarkan tanaman yang ditanam lewat `assign_plot`/`plots_by_plant`).
- `src/knowledge_base.rs` — `InMemoryRuleRepository` (aturan perlakuan per tanaman yang bisa
  ditulis pakar, versi otomatis `v1`/`v2`/... dengan riwayat) dan `KnowledgeBaseRuleEvaluator`
  (`RuleEvaluator` yang memakai aturan tersebut, jatuh ke `BasicRuleEvaluator` bila tak ada yang
  cocok).
- `src/api.rs` + `web/` — dashboard pakar lewat HTTP (axum): tambah tanaman, tambah/ubah aturan
  perlakuan, filter petak berdasarkan tanaman yang ditanam. Dashboard ini milik M5 sendiri
  (data/domain tanaman), terpisah dari dashboard time-series M3.

## Menjalankan dashboard pakar

```bash
cargo run -p m5_expert --example expert_dashboard
```

Buka `http://127.0.0.1:3001` (sudah terisi data contoh: tanaman "nanas"/"padi-gambut" dan satu
aturan perlakuan). Endpoint API: `GET/POST /api/v1/plants`, `GET/POST /api/v1/plots`,
`GET/POST /api/v1/rules`.

Form sengaja ringkas: tanaman cukup diberi **nama** (id dibuat otomatis oleh `plant_slug`,
mis. "Padi Gambut" -> `padi-gambut`); aturan cukup **tanaman, risiko, ambang, tindakan, prioritas**
(id aturan `R-<TANAMAN>-<RISIKO>-<n>` dibuat otomatis, fase/rasional/id ada di "Opsi lanjutan").
Tombol "Ubah" di tabel aturan mengisi form; menyimpan dengan id yang sama menjadi versi baru.

## Dijalankan lewat `soil_server` (aturan dipakai pipeline)

```bash
cargo run -p soil_server
```

Menjalankan demo pipeline lalu menyajikan dashboard yang sama di `http://127.0.0.1:3001`
(ubah dengan `SOIL_M5_ADDR`). Server ini juga menyimulasikan sensor hidup (bacaan palsu baru tiap 5 detik; ubah dengan
`SOIL_SIM_SECS`, isi `0` untuk mematikan). Menu pertama, "Tanaman & rekomendasi", dimuat ulang otomatis tiap
10 detik dan menampilkan tiap petak M3 dengan nama
tanamannya, skor risiko M4, dan rekomendasi M5 (API `GET /api/v1/recommendations` di `soil_server`; tidak
tersedia di contoh `expert_dashboard`). Di sini dashboard memakai `App::rules` dan `App::catalog`, jadi
aturan yang pakar isi ikut dibaca `App::assess_current`. M4 hanya tahu petak, bukan tanamannya:
`App::plant_of_plot` mencari tanaman dari kolom `plant` petak di M3 (dinormalkan dengan
`plant_slug`), lalu dari petak yang ditandai di dashboard M5. Fase tumbuh belum disimpan di mana
pun, jadi tetap diberikan pemanggil.

## Status

Mesin aturan dasar, basis pengetahuan pakar (katalog tanaman + aturan perlakuan bervesi), dan
dashboard HTTP-nya sudah berjalan dengan penyimpanan in-memory. Dashboard M5 sudah tersambung ke
`apps/soil_server` (lihat bagian di atas). Belum ada: penyimpanan tahan restart (database) dan
penggabungan dengan dashboard M3 (keduanya masih berbeda port/proses). Baca TODO di kepala `src/lib.rs`, lalu ganti/kembangkan tanpa
mengubah tanda tangan trait di `soil_contracts`.

## Aturan

- Hanya bergantung pada `soil_contracts` (jangan import crate modul lain).
- Tiap fitur harus punya tes dan dicatat di `docs/verification-matrix.md`.
- Perubahan kontrak: ajukan PR ke `crates/soil_contracts`, review oleh lead.
- Rencana modul: `docs/modules/`.

## Menjalankan tes

```bash
cargo test -p m5_expert
```
