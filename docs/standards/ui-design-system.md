# Standar UI/UX & VEPTRON HMI Design System (Unslop Edition)

Dokumen ini memadukan identitas visual **VEPTRON** (modern seperti Flutter versi sebelumnya) dengan disiplin desain **Unslop** (`.agents/skills/unslop/SKILL.md`) agar dashboard berbasis Rust (`eframe`/`egui` + `wgpu`) terlihat seperti kokpit otomotif yang dirancang penuh kesengajaan — bukan tampilan *dev tool* bawaan `egui` dan bebas *AI slop*.

---

## 1. Arah Desain 5-Baris (*Unslop Direction*)

- **Product:** Kokpit persepsi LiDAR 3D, kamera, navigasi peta, dan telemetri real-time untuk insinyur & operator keselamatan kendaraan otonom MEVI.
- **Character:** `calm, exact, grounded` (tenang, presisi, teknis — tanpa hiasan futuristik berlebihan).
- **World:** Instrumentasi otomotif dan telemetri uji lapangan — permukaan matte ber-kontras tajam untuk cahaya siang (Light Mode) dan permukaan ink gelap minim silau untuk kabin malam (Dark Mode).
- **Moments:** Hanya dua titik kekayaan warna & material di seluruh aplikasi:
  1. **Viewport LiDAR 3D GPU** (point cloud semantik 6 kelas + solid shaded 3D bounding box + model `.glb` MEVI).
  2. **Grafik Telemetri Utama di halaman Data** (kurva bersih dengan grid muted dan angka mono tabular).
  Seluruh *chrome* (rail, header, kartu, input, tombol) tetap tenang agar data sensor selalu menjadi fokus utama.
- **Signature:** Satu indikator kompak **Live Pipeline Telemetry Pill** (`10.0 Hz · 34 ms · Live` atau `Rosbag 1.0x`) dengan status dot tunggal + **SideNavRail 84px** dengan bar tepi aktif `3×26px`.

---

## 2. Design Tokens — Ink Neutral Ramp (Single Source of Truth)

Dilarang menuliskan warna hex/RGB ad-hoc di dalam kode halaman/widget. Semua warna wajib berasal dari `ThemeTokens` yang mengikuti **Ink Neutral Ramp** (`unslop/references/tokens.md`):

| Semantic Token | Light Mode (Default) | Dark Mode (Cockpit) | Penggunaan |
| :--- | :--- | :--- | :--- |
| `rail_bg` | `#1565C0` | `#07080D` | Latar belakang `SideNavRail` (84px) |
| `rail_active_bg` | `#FFFFFFEB` | `#1A1E28` | Pill aktif nav rail (tanpa glow neon) |
| `rail_active_fg` | `#1565C0` | `#EEF0F5` | Ikon aktif pada nav rail |
| `rail_edge_bar` | `#FFFFFF` | `#22B2FF` | Bar aksen vertikal `3×26px` di sisi kiri item aktif |
| `bg_canvas` | `#F5F7FA` | `#0B0D14` | Latar belakang halaman utama |
| `bg_surface` | `#FFFFFF` | `#11141C` | Kartu utama, header card, frame viewport |
| `bg_raised` | `#ECEFF4` | `#1A1E28` | Input, segmented control, tombol sekunder, active row |
| `border_hairline` | `#11182714` (8%) | `#EEF0F514` (8%) | Garis batas kartu dan pemisah halus |
| `text_primary` | `#111827` | `#EEF0F5` | Judul, nilai telemetri utama |
| `text_secondary` | `#4B5565` | `#A3A9B8` | Subtitle, label kontrol, legenda |
| `text_muted` | `#6B7487` | `#7A8296` | Metadata, satuan, ikon sekunder |
| `accent_primary` | `#1565C0` | `#22B2FF` | Aksi utama, seleksi aktif, jalur rute |
| `accent_on_primary` | `#FFFFFF` | `#07080D` | Teks di atas tombol aksen (kontras ≥ 4.5:1) |
| `status_ok` | `#16A34A` | `#4CC38A` | Terhubung, kondisi normal, tujuan tercapai |
| `status_warn` | `#D97706` | `#F59E0B` | Peringatan stale, baterai sedang, playback paused |
| `status_danger` | `#DC2626` | `#E5484D` | Emergency Stop, terputus, alert rintangan |

### Palet Semantik Persepsi LiDAR (Domain Moment)
- `0 Unknown`: `#E6007E` • `1 Road`: `#1F4E9C` • `2 Vegetation`: `#2E8B2E` • `3 Building`: `#C97B2E` • `4 Vehicle`: `#7B2CBF` • `5 Person`: `#E00000`.
- Bounding Box Classes: `Car (Mobil)` `#7B2CBF`, `Truck (Truk)` `#0EA5E9`, `Bus` `#6366F1`, `Motorcycle (Motor)` `#F97316`, `Bicycle (Sepeda)` `#22C55E`, `Person (Orang)` `#E00000`, `Obstacle (Halangan)` `#FACC15`.

---

## 3. Tipografi, Spacing, Radius & Ikon (Anti-Slop Rules)

1. **Font Bundled Lokal (100% Offline):**
   - UI: **DM Sans** (bobot `400 Regular`, `500 Medium`, `600 SemiBold` — hindari bobot 800–900!).
   - Angka, Telemetri, Koordinat, Timer, FPS/Latency: **JetBrains Mono** (`400/500`, *tabular numerals*).
2. **Aturan Teks & Copy:**
   - **Sentence case** di seluruh UI (`Connection mode`, bukan `CONNECTION MODE`).
   - Dilarang tanda seru (`!`), dilarang titik di akhir label/tombol pendek, dilarang kata hype (`Supercharge`, `AI-powered`), dilarang italic untuk penekanan.
   - Satu format angka konsisten per metrik (mis. kecepatan `12.4 km/h`, jarak `0.35 km`, latensi `34 ms`).
3. **Skala Spacing Ketat 4px:**
   - Hanya kelipatan 4px (`4, 8, 12, 16, 20, 24, 32`).
   - Jarak di dalam grup lebih kecil dari jarak antar grup; seluruh baris daftar berbagi tinggi (`36px` default / `44px` touch) dan padding seragam.
4. **Nested Radius:**
   - Kartu/Panel luar: `12px` → padding `4px` → inner viewport (`Kamera`, `LiDAR 3D`, `Peta`): `8px`.
   - Kontrol, input, tombol: `8px`. Keycap/tag kecil: `6px`. Nav rail pill (`48×48`): `14px`.
5. **Ikonografi:**
   - **Zero emoji** di seluruh UI (ganti semua `🚗`, `📼`, `📊`, `🛑` lama!).
   - Hanya satu set ikon vektor: **Lucide SVG** (`16px` untuk header/button, `20px` untuk nav rail), stroke `1.5`, warna mengikuti `text_secondary` / `text_muted` (bukan warna-warni acak).
6. **Kedalaman (Depth) & Motion:**
   - **Dark Mode:** Kedalaman dari *surface steps* (`#0B0D14 → #11141C → #1A1E28`) + hairline `8%`, **tanpa colored glow / neon shadow**.
   - **Light Mode:** Shadow netral tipis (`0 1px 2px rgba(0,0,0,0.05)` pada kartu, `0 8px 24px rgba(0,0,0,0.06)` pada HUD mengambang).
   - **Motion:** Durasi `120–180ms` untuk hover/toggle, easing halus, **tanpa** `animate-pulse` pada elemen statis atau animasi memantul (*bouncy springs*).

---

## 4. Anatomi Shell 5 Halaman (`SideNavRail` 84px)

Urutan menu tetap di kiri (`84px`):
1. **Peta** (`map`) — Full-bleed map + search bar atas-kiri + jam/status atas-kanan + kompas + kartu rute bawah-kiri + tombol Center/Fit + E-Stop.
2. **Kamera** (`camera`) — Header instrumental `56px` + nested frame `12px→8px` video ZED 2i RGB (Live MJPEG atau Rosbag in-memory RGB) + overlay playback ringkas saat mode Rosbag.
3. **LiDAR 3D** (`radar`) — Header instrumental `56px` (dengan Live Pipeline Telemetry Pill + preset `BEV | 3D` + `Reset POV` + layer toggles `Box 3D`, `Path`, `Rings`) + full GPU `wgpu` 3D viewport + legenda semantik ringkas & playback transport bar saat mode Rosbag.
4. **Data** (`database`) — Header `56px` + baris 4 compact stat cards (angka tabular murni, tanpa sparkline dekoratif) + layout asimetris (chart utama lebar 2/3 untuk Trajectory / Steering & CTE / Control System + panel kontrol CSV Recorder 2–20 Hz di kanan 1/3).
5. **Settings** (`settings`) — Proporsi 2 kolom `5 : 6`: kiri = Data Source (`Live ROS` vs `Direct Rosbag`), URL/file picker, playback speed/loop; kanan = Real-Time Perception Engine config (profil `Balanced` / `Ultra-Lite` / `High-Accuracy`, status EP TensorRT/CUDA/CPU, monitor latensi/FPS/RAM live per tahap) + tombol `About`.
- Di bagian bawah `SideNavRail`: Divider hairline + tombol Toggle `Light / Dark`.
