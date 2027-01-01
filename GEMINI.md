# VEPTRON Dashboard & Real-Time Perception (Rust) — Engineering Rules & Standards

> **Target Platform:** Development on Windows (`x86_64-pc-windows-msvc`), Production Deployment on **NVIDIA Jetson Xavier NX** (`aarch64-unknown-linux-gnu`, L4T R35.x / JetPack 5.1.x, 6-core ARMv8.2, 384-core Volta GPU + 48 Tensor Cores, 8 GB Unified RAM).
> **Stack:** `eframe` (`egui`) + `wgpu` (Native GPU 3D) + `tokio` (Async I/O) + `ort` (ONNX Runtime TensorRT FP16 / CUDA / DirectML).
> **Scope (5 Halaman):** `Peta` • `Kamera` • `LiDAR 3D` • `Data` • `Settings` (**Depth 3D** dan **BEV Driving View** tidak termasuk).

Aturan ini bersifat **mengikat (non-negotiable)** untuk seluruh kode, arsitektur, persepsi real-time, dan UI pada proyek **VEPTRON Rust**. Dokumen referensi rinci:
- Audit proyek Flutter lama: `docs/audit-flutter-architecture.md`
- Rencana Implementasi Lengkap: `docs/IMPLEMENTATION_PLAN.md`
- Arsitektur & Cargo Workspace: `docs/standards/architecture-and-workspace.md`
- Sistem Desain & Unslop HMI: `docs/standards/ui-design-system.md`
- Performa & GPU Jetson Xavier NX: `docs/standards/jetson-performance-and-gpu.md`
- Keamanan, Keselamatan (Safety) & Kualitas Kode: `docs/standards/security-safety-and-quality.md`
- Skill Desain Anti-Slop: `.agents/skills/unslop/SKILL.md`

---

## 1. Prinsip Arsitektur & Multi-Crate Cargo Workspace

1. **Strict Acyclic Dependency DAG (7 Crates):**
   - `veptron-core`: Domain model murni, struct frame LiDAR/RGB/Objek/Telemetri, validasi payload, matematika koordinat (SE(2), transformasi GPS→ego, kinematic trajectory), ring buffer, state machine safety/navigasi. **Zero dependency ke UI, GPU, AI, atau network I/O.**
   - `veptron-bag`: Pure-Rust **streaming** ROS1 `.bag` v2.0 reader (membaca chunk LZ4/raw on-the-fly di memori, **zero disk extraction**, mendukung Play/Pause/Loop/Speed/Seek).
   - `veptron-perception`: Engine persepsi **100% kausal, single-pass, in-memory** (Causal Approx-Time Sync, LevelTransform online, `YOLO11-seg` ONNX/TRT in-memory `&[u8]`, `CenterPoint` strided + ego-odom propagation, Zhang-2017 L-Shape, `CausalTracker3D`, Fast Geometric LiDAR Segmentation 6 kelas). **Dilarang menulis file sementara `.npy/.png/.json` ke disk.**
   - `veptron-transport`: Klien WebSocket `rosbridge`, HTTP MJPEG video decoder, REST/offline routing, heartbeat watchdog (async Tokio).
   - `veptron-storage`: Persistensi konfigurasi (TOML), CSV Sensor Recorder (async buffered writer, hanya saat user merekam), pemuat peta GeoJSON/waypoints.
   - `veptron-render`: Pipeline rendering 3D GPU-native (`wgpu` + MSAA 4x): point cloud LiDAR 6 kelas, 3D solid shaded bounding box, trajectory/waypoint ribbon, grid & cincin jarak, dan loader `.glb` ego car MEVI.
   - `veptron-ui`: Design tokens (`Ink` neutral ramp Light/Dark mengikuti **unslop**), komponen HMI reusable (Lucide vector icons, DM Sans + JetBrains Mono), shell `SideNavRail` 84px (5 menu + theme toggle), dan 5 halaman dashboard.
   - `veptron-app`: Binary entry point, Dependency Injection eksplisit, orkestrasi thread (UI `wgpu` + Tokio I/O + Perception worker).
2. **Dilarang God Objects, Global Singletons & Offline Multi-Pass:**
   - Tidak ada `static mut` / singleton global. Semua channel dan state di-inject secara eksplisit.
   - Dilarang menambah kembali fase yang sudah dieliminasi (Fase 6 SegFormer, Fase 6b CamCloud, Fase 7–9 Road Polygon/Scene, Fase 10 Python stream, `offline_passes.rs`, atau future-GPS hindsight waypoints).
3. **Batas Ukuran File:**
   - Maksimal **~400–500 baris per file** (kecuali shader WGSL terstruktur). Dilarang keras menyimpan array mesh 3D hardcoded di source code Rust; muat model `.glb` dari `assets/models/`.
4. **Decoupled Real-Time Concurrency & Drop-Oldest Backpressure:**
   - UI thread (60 FPS) **TIDAK BOLEH** melakukan blocking I/O, inferensi AI, decoding JPEG/bag, atau parsing JSON besar.
   - Semua data persepsi & sensor mengalir via **`tokio::sync::watch<Arc<T>>`** (*zero-copy* + *drop-oldest*) dan perintah UI→Backend via bounded MPSC channel. Memori harus konstan $O(1)$ meskipun kendaraan berjalan berjam-jam.

---

## 2. Prinsip Persepsi Real-Time (Zero-Disk, 100% Causal, Live = Rosbag)

1. **Satu Jalur Persepsi untuk Live dan Rosbag:**
   - Baik sumber **Live ROS** maupun **Direct `.bag` Rosbag Playback** menyuplai `RawSensorPacket` ke **Causal Synchronizer + `RealtimePerceptionEngine` yang sama persis**.
   - **Zero Disk Intermediate Cache:** Tidak ada ekstraksi folder `rgb/`, `lidar/`, `depth/`, `fase3_deteksi/`, atau `VMC1` mask cache saat playback/live. Semua diproses di RAM memakai buffer reusable (*ring buffer* & *scratch buffer*).
2. **Kompatibilitas Waypoint Kausal:**
   - Tidak memakai waypoint masa depan dari GPS rosbag (`fase1b`).
   - Jika ada rute misi aktif (dari halaman **Peta** / GeoJSON / `/waypoints_array`), transformasikan titik rute ke ego-frame secara real-time. Jika tidak ada misi aktif, tampilkan **Predicted Kinematic Path** (kurva Ackermann dari `steering_angle` + `velocity`) atau biarkan tersembunyi sesuai toggle user.
3. **Model AI & Target Latensi Jetson Xavier NX (10 Hz LiDAR = 100 ms budget):**
   - Prioritas Execution Provider: `TensorRT (FP16 + engine cache)` → `CUDA` → `DirectML` (Windows) → `CPU`.
   - Default Jetson (`Balanced`): `YOLO11s-seg` (`384×640` FP16) + `CenterPoint Base` (keyframe stride 3 + SE(2) odom propagation 10 Hz) + Fast Geometric LiDAR Segmentation → target total `< 45 ms/frame`.

---

## 3. Konsistensi UI & Aturan Anti-Slop (`unslop`)

Seluruh antarmuka wajib mengikuti `.agents/skills/unslop/SKILL.md` dan `docs/standards/ui-design-system.md`:
1. **Single Source of Truth (`ThemeTokens`) — Ink Neutral Ramp:**
   - Dilarang menulis warna hex/RGB ad-hoc di halaman/widget.
   - **Light Mode (Default):** Canvas `#F5F7FA`, Card `#FFFFFF`, Raised `#ECEFF4`, Hairline `#11182714`, Primary Text `#111827`, Secondary `#4B5565`, Accent `#1565C0`, `SideNavRail` biru solid/subtle `#1565C0`.
   - **Dark Mode (Cockpit):** Canvas `#0B0D14`, Card `#11141C`, Raised `#1A1E28`, Hairline `#EEF0F514`, Primary Text `#EEF0F5`, Secondary `#A3A9B8`, Accent `#22B2FF`, `SideNavRail` `#07080D`.
2. **Zero AI Slop:**
   - **Dilarang:** emoji sebagai ikon/label, *colored glows* / neon borders menyala di kartu biasa, gradient antar-hue (ungu-biru), huruf kapital berjarak lebar (`NAVIGATION`), tanda seru di UI, teks hype, sparkline dekoratif di stat card, atau animasi berdenyut (`animate-pulse`) pada elemen statis.
   - **Wajib:** ikon vektor **Lucide** seragam (`16–18px`, stroke `1.5`), spacing ketat kelipatan **4px**, nested radius presisi (`12px` luar → `4px` padding → `8px` frame dalam), tipografi offline **DM Sans** (400/500/600) + **JetBrains Mono** (`tabular-nums`) untuk seluruh angka telemetri.
   - **Quiet Chrome, Rich Moments:** Chrome (nav rail, header, kartu, tombol) tetap tenang; kekayaan visual difokuskan pada 2 momen utama: **LiDAR 3D GPU Viewport** dan **Telemetry Primary Chart**.
3. **Konsistensi Shell 5 Halaman:**
   - `SideNavRail` kiri (`84px`) tetap terlihat di semua 5 halaman (`Peta`, `Kamera`, `LiDAR 3D`, `Data`, `Settings`) + divider tipis + toggle tema Light/Dark di bawah.

---

## 4. Ringan & Optimal untuk NVIDIA Jetson Xavier NX

1. **Zero WebView / Zero Embedded Browser:** Seluruh 3D dirender native via **`wgpu`** (Vulkan/GLES di Jetson Volta, DX12/Vulkan di Windows).
2. **Anggaran Memori & CPU (8 GB Unified RAM):**
   - Dashboard UI + 3D Render: `< 150 MB` idle, `< 260 MB` aktif.
   - Total proses terpadu (Dashboard + AI Perception FP16 TensorRT): `< 1.8–2.2 GB` unified RAM, sehingga > 5.5 GB tetap lega untuk OS/ROS/CBF.
   - UI Frame Rate: `60 FPS` pada halaman aktif, *adaptive/on-demand repaint* pada halaman statis (`Settings`).
3. **Zero-Allocation Hot Path:** Pre-allocate GPU vertex/instance buffers dan scratch buffers di `veptron-perception` & `veptron-render`. Hentikan upload tekstur MJPEG saat halaman `Kamera` tidak aktif.

---

## 5. Keamanan (Security), Safety-Critical HMI & Kualitas Kode

1. **Zero Unsafe & Zero Panic di Produksi:**
   - `unsafe_code = "forbid"` di workspace lints.
   - `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"`, `clippy::panic = "deny"`, `clippy::dbg_macro = "deny"`.
2. **Zero Command Injection & Secrets Hygiene:**
   - Dilarang memanggil shell (`powershell -Command`, `cmd /C`, `bash -c`). Semua proses eksternal memakai `Command::new(bin).args([...])` + validasi path.
   - Dilarang membundel `.env`/API key ke binary atau aset; aplikasi wajib berjalan **100% offline** tanpa API key; redact rahasia sebelum logging.
3. **Validasi Input & Proteksi DoS/OOM:**
   - Batasi ukuran frame WS (maks `2 MB`), JPEG (maks `2 MB`), jumlah titik per scan LiDAR (maks `150_000`), dan tolak semua `NaN`/`Inf` sebelum masuk ke pipeline AI/GPU.
4. **Safety-Critical Vehicle Controls & Watchdog:**
   - **Stale Watchdog (`3.0 detik`):** Jika stream sensor/ROS terputus > 3 detik, bersihkan cache persepsi 3D dan tampilkan indikator `STALE / DISCONNECTED` yang jelas.
   - **Emergency Stop (`/cbf/emergency_stop`):** Akses 1-klik tanpa hambatan modal, latch aktif hingga dilepas eksplisit.
   - **Interlock Kendali:** Validasi state-machine untuk pembatalan navigasi aktif dan mode kendali.
5. **Observabilitas & Verifikasi:**
   - Gunakan `tracing` dengan rolling log terbatas (bukan `println!` di library crates).
   - Wajib memiliki contract & state-machine unit tests di `veptron-core`, `veptron-bag`, dan `veptron-perception`.
   - Jalankan `cargo check --workspace` / `cargo clippy` / `cargo test` secara terarah saat memverifikasi perubahan kode.
