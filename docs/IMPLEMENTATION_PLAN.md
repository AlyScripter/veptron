# VEPTRON Rust — Blueprint Arsitektur, Rombak Pipeline Real-Time & Plan Implementasi

> **Scope Final:** 5 Halaman Dashboard (**Peta**, **Kamera**, **LiDAR 3D**, **Data**, **Settings**) + **Real-Time In-Memory Streaming Perception Engine** (satu jalur terpadu untuk **Live ROS** dan **Direct `.bag` Rosbag Playback**, *zero disk extraction*).
> **Stack:** Rust (`eframe` / `egui`) + `wgpu` (GPU 3D Native) + `tokio` + `ort` (TensorRT FP16 / CUDA / DirectML / CPU).
> **Target:** Development di Windows (`x86_64-pc-windows-msvc`) → Deployment di **NVIDIA Jetson Xavier NX** (`aarch64-unknown-linux-gnu`, JetPack 5.1.x / L4T R35.x, 8 GB Unified RAM, Volta GPU).

---

## 1. Rombak Total Pipeline Fase 1–9 → Real-Time In-Memory Streaming Engine

Dengan dihapusnya menu **Depth 3D** dan **BEV Driving View**, lebih dari **55% beban komputasi dan memori** pada pipeline lama tidak lagi dibutuhkan. Di bawah ini adalah peta transformasi eksak dari 11 fase offline lama ke arsitektur **4-Tahap Real-Time In-Memory**:

### A. Tabel Eliminasi & Transformasi Fase Lama

| Fase Lama | Fungsi Sebelumnya | Status Baru | Alasan & Pengganti Real-Time |
| :--- | :--- | :--- | :--- |
| **Fase 1** (`extract_sync`) | Ekstrak seluruh `.bag` ke ribuan file `.npy`, `.png`, `sync_table.csv` di disk | **DIROMBAK TOTAL → In-Memory Stream** | Diganti `DirectBagSource` (`veptron-bag`) yang membaca chunk LZ4/raw sekuensial di RAM (~1–4 MB/chunk) + `CausalSyncBuffer` (`±50 ms`, anchor LiDAR 10 Hz). **Zero disk write.** |
| **Fase 1b** (`waypoints`) | Membaca seluruh GPS masa depan lalu Gaussian smooth global (*hindsight*) | **DIHAPUS (Non-Causal)** | Mustahil di Live mode! Diganti **2 sumber kausal**: (1) Proyeksi real-time *Active Mission Route* dari menu **Peta** (`/waypoints_array` / GeoJSON) ke ego-frame, atau (2) **Predicted Kinematic Path** (busur Ackermann dari `steering_angle` + `velocity`) jika tidak ada misi aktif. |
| **Fase 2** (`calibration`) | Validasi batch 20 frame dari disk + tulis `calib_config.json` | **DISATUKAN → Startup Init** | Muat `config/rig_extrinsics.json` (`T_lidar_to_cam`) saat startup + ambil `K, D, W, H` dari pesan pertama `/camera_info` (Live atau `.bag`) dengan fallback ZED 2i terkalibrasi. |
| **Fase 3** (`detection`) | `RealtimePerceptionPipeline` (CenterPoint + YOLO11-seg + L-Shape + `CausalTracker3D`) + `offline_passes.rs` + `VMC1` disk cache | **DIOPTIMALKAN → Stage 2 In-Memory** | Hapus `offline_passes.rs` dan `VMC1` disk cache. Ubah `YoloSegEngine` agar menerima `&RgbFrame` di RAM (bukan `image::open(path)`!). Tambah **TensorRT FP16 EP** untuk Jetson Volta. |
| **Fase 4** (`lidar_seg`) | Segmentasi 6 kelas (400 iterasi RANSAC + range-image roughness) baca/tulis `.npy` | **DIPERCEPAT → Stage 3 In-Memory** | Digabung dengan Fase 5 menjadi `FastLidarSegmenter`: scratch buffer pre-allocated, ganti 400-iter RANSAC dengan **Fast Planar Ground Fit** (target `< 4 ms` di Jetson ARM64). |
| **Fase 5** (`payload`) | Batch 24-frame ground leveling + voxel downsampling + tulis JSON `/bev/frame` | **DIGABUNG → Stage 3 Zero-Copy** | Ganti batch 24-frame dengan **Causal Online `LevelTransform`** (prior ekstrinsik + bootstrap 3–5 frame awal + EMA). Output langsung `Arc<LidarSceneFrame>` biner siap GPU (tanpa JSON encode/decode internal!). |
| **Fase 6** (`SegFormer`) | Segmentasi jalan kamera (105 MB ONNX) untuk BEV Driving View | **DIHAPUS TOTAL** | Menu BEV dihapus. Hemat **105 MB model + ~500 MB VRAM + 35–60 ms/frame**. |
| **Fase 6b** (`CamCloud`) | Point cloud RGB-D `/bev/camcloud` untuk Depth 3D | **DIHAPUS TOTAL** | Menu Depth 3D dihapus. Hemat Base64 encoding, disk cache VMC1, dan 20k titik/frame. |
| **Fase 7, 8, 9** (`road_*`) | Mask fusion, road polygon, road scene v4 | **DIHAPUS TOTAL** | Hanya dipakai menu BEV Driving View. |
| **Fase 10** (`fase10_stream.py`) | Python `roslibpy` + HTTP MJPEG playback dari folder output | **DIHAPUS TOTAL** | Digantikan langsung oleh in-process streaming `veptron-bag` → `veptron-perception` → `watch<Arc<T>>` → `veptron-ui`. |

---

### B. Analisis Fitur Non-Causal (Yang Tidak Bisa Real-Time) & Keputusan Terbaik

| Komponen Non-Causal | Kenapa Tidak Bisa Real-Time | Solusi Optimal di VEPTRON Rust |
| :--- | :--- | :--- |
| **1. Future-GPS Waypoints (`fase1b`)** | Membutuhkan koordinat GPS $t+1 \dots t+N$ yang belum terjadi saat mobil melaju live. | **Dual Causal Path:** (a) Saat ada misi aktif di halaman **Peta** (GeoJSON BRIN / OSRM / `/waypoints_array`), proyeksikan titik rute 25 m ke depan ke ego-frame secara real-time memakai `(lat, lon, yaw)` saat ini. (b) Saat tidak ada misi aktif (mis. replay rosbag biasa), tampilkan **Kinematic Predicted Trajectory** dari `steering_angle` + `velocity` (bisa di-toggle on/off di viewport LiDAR 3D). |
| **2. `offline_passes.rs` (Track Stitching, Global Yaw Lock, Temporal Gap Fill)** | Melihat seluruh rentang frame masa depan untuk menyambung ID dan menginterpolasi dropout. | **`CausalTracker3D::update_with_coast`** (sudah teruji di kode Rust lama!): melacak di *world frame SE(2)* dengan EMA orientasi + *heading disambiguation* dari vektor kecepatan dan mempertahankan track terkonfirmasi (*coasting*) hingga 3 frame saat dropout — 100% kausal, nol kedip. |
| **3. Batch Ground-Plane Leveling (24 frame Fase 5)** | Mengambil sampel 24 frame dari awal hingga akhir rekaman untuk fitting bidang jalan global. | **Online `LevelTransform`:** mulai dari prior ekstrinsik `T_lidar_to_cam`, lakukan *least-squares trimming* pada 3–5 scan pertama (bootstrap `< 0.5 detik`), lalu update pelan dengan EMA ($\alpha = 0.05$, batas deviasi $\le 6^\circ$ dari prior). |
| **4. Global GPS Interpolation (`fase1`)** | Menginterpolasi celah GPS di antara timestamp masa lalu dan masa depan. | **Causal Hold + Odom Dead-Reckoning:** gunakan posisi GPS terakhir + integrasi delta odom/velocity untuk celah singkat (`< 2.0 detik`); jika `> 3.0 detik`, tandai GPS *stale*. |

---

### C. Alur Data 4-Tahap In-Memory (Identik untuk Live & Rosbag!)

```text
           ┌───────────────────────────────┐        ┌──────────────────────────────────────┐
           │      MODE A: LIVE VEHICLE     │        │     MODE B: DIRECT ROSBAG (.bag)     │
           │ • ROS1 Native TCPROS (Jetson) │        │ • Pure-Rust Chunk Streamer (LZ4/Raw) │
           │ • atau Rosbridge WS + MJPEG   │        │ • Zero Disk Extract (~2–4 MB RAM)    │
           │   (Windows / Remote)          │        │ • Play/Pause/Loop/Seek/0.5x–2.0x     │
           └───────────────┬───────────────┘        └──────────────────┬───────────────────┘
                           └─────────────────────┬─────────────────────┘
                                                 ▼  RawSensorPacket (bounded channel)
                     ┌──────────────────────────────────────────────────────────┐
                     │ STAGE 1: Causal Approximate-Time Synchronizer (±50 ms)   │
                     │ • Anchor: LiDAR /velodyne_points (10 Hz)                 │
                     │ • Pasangkan RGB + Depth + Odom + IMU + GPS + Vel + Steer │
                     │ • Bangun FrameBundle di RAM (Arc<[f32]>, Arc<RgbFrame>)  │
                     └───────────────────────────┬──────────────────────────────┘
                                                 ▼
                     ┌──────────────────────────────────────────────────────────┐
                     │ STAGE 2: Hybrid 3D Object Perception (GPU TensorRT/CUDA) │
                     │ • LevelTransform (online) + 5-Sweep Causal Densifier     │
                     │ • Branch A: CenterPoint Base FP16 (stride 3 + SE(2) prop)│
                     │ • Branch B: YOLO11s-seg FP16 in-memory (&[u8], 384x640)  │
                     │ • Eroded Mask Frustum + DBSCAN + Zhang-2017 L-Shape      │
                     │ • Camera–LiDAR Late Fusion + CausalTracker3D (coast)     │
                     └───────────────────────────┬──────────────────────────────┘
                                                 ▼
                     ┌──────────────────────────────────────────────────────────┐
                     │ STAGE 3: Fast Geometric LiDAR Segmentation & GPU Pack    │
                     │ • Scratch-buffer Range Image + Fast Planar Ground Fit    │
                     │ • 6 Kelas: Unknown, Road, Veg, Building, Vehicle, Person │
                     │ • Override titik di dalam 3D BBox -> Vehicle / Person    │
                     │ • Pack langsung ke Vec<LidarPointGpu> (16B/pt) + Objects │
                     └───────────────────────────┬──────────────────────────────┘
                                                 ▼  tokio::sync::watch<Arc<LidarSceneFrame>> (drop-oldest)
                     ┌──────────────────────────────────────────────────────────┐
                     │ STAGE 4: VEPTRON Rust Dashboard (eframe / egui + wgpu)   │
                     │ • GPU 3D Viewport 60 FPS (MSAA 4x, zero CPU projection)  │
                     │ • 5 Menu: Peta • Kamera • LiDAR 3D • Data • Settings     │
                     └──────────────────────────────────────────────────────────┘
```

---

## 2. Riset Model AI & Anggaran Performa (Jetson Xavier NX — 10 Hz Real-Time)

LiDAR Velodyne bekerja pada **10 Hz** (anggaran waktu keras **`100 ms/frame`**). Dengan menghapus SegFormer, seluruh kapasitas GPU Volta (384-core + 48 Tensor Cores) dapat difokuskan pada persepsi objek 3D dan rendering UI.

### A. Pemilihan Model & Execution Provider Optimal

| Modul | Kandidat Dipertimbangkan | Pilihan Utama (Default Jetson) | Opsi Alternatif (Switchable di Settings) | Estimasi Latensi di Jetson Xavier NX (TRT FP16) |
| :--- | :--- | :--- | :--- | :--- |
| **2D Instance Seg (Kamera)** | `YOLO11l-seg` (105 MB) vs `YOLO11s-seg` (38 MB) vs `YOLO11n-seg` (11 MB) | **`YOLO11s-seg` (ONNX → TensorRT FP16, `384×640`)** — keseimbangan terbaik akurasi mask Pejalan Kaki/Motor + kecepatan | `YOLO11n-seg` (*Ultra-Lite* / 10W mode) atau `YOLO11l-seg` (*High-Accuracy* Desktop/AGX) | **`12–18 ms`** (`YOLO11n-seg`: `6–9 ms`) |
| **3D LiDAR Detector 360°** | `CenterPoint Short-Range` (voxel 0.16m) vs `CenterPoint Base` (voxel 0.32m) | **`CenterPoint Base` FP16 + Stride 3 (~3.3 Hz keyframe) + SE(2) Odom Propagation 10 Hz** | *Ultra-Lite*: Camera-Guided L-Shape only (tanpa CP) / stride 4; *High-Accuracy*: `Short-Range` stride 2 | **`~8–11 ms`** teramortisasi (`24–33 ms` tiap 3 frame) |
| **Fusion + L-Shape + Tracker** | 8-pass offline vs Single-pass causal | **Zhang-2017 Constrained L-Shape + `CausalTracker3D::update_with_coast`** (CPU Rust) | — | **`3–5 ms`** |
| **LiDAR 6-Class Semantic Seg** | 400-iter RANSAC vs Fast Planar Ground Fit | **Fast Range-Image + Concentric Ground Fit** (pre-allocated scratch buffers, Rayon) | Toggleable mode *Fast* vs *High-Detail* | **`3–5 ms`** |
| **Total Persepsi End-to-End** | Budget keras = `100 ms` (10 Hz) | **Total Profil `Balanced`: `~28–42 ms/frame`** | Profil `Ultra-Lite`: `~12–20 ms/frame` | **Headroom > 55% di Jetson Xavier NX!** |

### B. Strategi Transportasi Data Live di Jetson (Anti Bottleneck `rosbridge`)

> [!IMPORTANT]
> Mengirim raw `/velodyne_points` (`PointCloud2`, ~1.5 MB/frame @ 10 Hz) melalui **`rosbridge_websocket` JSON** membebani CPU Python `rosbridge` hingga >80% di Jetson.

Oleh karena itu, abstraksi `trait SensorSource` di `veptron-transport` dirancang mendukung **2 jalur Live**:
1. **`RosbridgeLiveSource` (Cross-Platform Windows + Linux):**
   - Koneksi ke `ws://<host>:9090` (`rosbridge`) untuk semua topik telemetri ringan (`/latitude`, `/longitude`, `/velocity`, `/steering_angle`, `/cte`, `/heading_error`, `/cbf/*`, `/imu`, `/odom`, `/scan`), perintah keluar (`/navigation_command`, `/waypoints_array`, `/cbf/emergency_stop`), serta MJPEG `:8080` untuk kamera.
   - Jika node eksternal sudah mempublikasikan `/bev/frame`, klien juga dapat menerimanya langsung (kompatibel mundur!).
2. **`NativeRos1Source` (Linux / Jetson Feature `ros1-native` via TCPROS murni Rust):**
   - Langsung subscribe topik biner ROS1 (`/velodyne_points`, `/zed2i/zed_node/left/image_rect_color`, `/zed2i/zed_node/depth/depth_registered`, `/zed2i/zed_node/odom`) over localhost TCPROS di Jetson — **nol serialisasi JSON, < 2% CPU overhead!**
3. **`DirectBagSource` (Windows + Linux, Pure-Rust `veptron-bag`):**
   - Memutar berkas `.bag` langsung dari disk secara streaming di memori (dengan indeks chunk untuk **Seek**, **Play/Pause**, **Loop**, **Speed `0.5x–2.0x`**) — bekerja 100% identik di Windows tanpa Docker dan tanpa ROS terinstall!

---

## 3. Rencana Desain UI/UX 5 Halaman (*Unslop* + Modern Native `egui/wgpu`)

Agar UI Rust (`eframe/egui`) tampil se-modern Flutter — bersih, tajam, proporsional, dan **0% AI slop** — kita mengunci aturan `.agents/skills/unslop/SKILL.md`:

### A. Fondasi Visual Anti-Slop untuk `egui`
1. **Override Total `egui::Visuals` & `Style`:** Tidak ada satupun widget bergaya abu-abu default `egui`. Semua komponen dibungkus dalam crate `veptron-ui/src/components/`:
   - `VepCard` (radius `12px`, hairline `8%`, shadow lembut hanya di Light Mode, nol glow neon di Dark Mode).
   - `PageHeader` (tinggi tetap `56px`, ikon Lucide `16px`, judul `14px` SemiBold, subtitle `11px` muted, slot kontrol kanan opsional).
   - `SegmentedToggle` (untuk `BEV | 3D`, `Live | Rosbag`, `Balanced | Ultra-Lite | High-Accuracy`).
   - `StatCard` (hanya label + angka besar tabular `JetBrains Mono` + pembanding/satuan — **tanpa sparkline dekoratif**).
   - `ActionButton` (`Primary`, `Secondary`, `Danger / E-Stop` dengan kontras ≥ 4.5:1).
   - `PlaybackBar` (muncul kompak saat mode Rosbag: tombol Play/Pause, slider timeline seek, speed selector `0.5x / 1.0x / 1.5x / 2.0x`, toggle Loop, timestamp mono `00:42 / 02:18`).
2. **Tipografi & Ikonografi:**
   - **DM Sans** (400/500/600) + **JetBrains Mono** (400/500) di-embed dari `assets/fonts/` (100% offline).
   - **Lucide SVG Icons** di-rasterisasi tajam sesuai DPI ke atlas tekstur — **nol emoji** di seluruh aplikasi.
3. **Shell Persisten (`SideNavRail` — 84px Kiri):**
   - Light Mode: latar `#1565C0`, pill aktif putih lembut `#FFFFFFEB` + ikon `#1565C0` + bar tepi putih `3×26px`.
   - Dark Mode: latar `#07080D`, pill aktif raised `#1A1E28` + ikon `#EEF0F5` + bar tepi `#22B2FF` `3×26px` (tenang, tanpa neon blur).
   - Urutan tetap 5 menu: **Peta**, **Kamera**, **LiDAR 3D**, **Data**, **Settings** → hairline divider → tombol Toggle **Light / Dark**.

### B. Rancangan Detail Tiap Halaman (5 Menu)

#### 1. Menu `Peta` (Navigasi & Misi)
- **Layout:** Full-bleed map canvas (`walkers` crate: OSM tiles + disk/RAM cache offline maks 128 tile + layer overlay GeoJSON rute internal BRIN).
- **Floating HUD (tenang, *nested radius* `12px`, tanpa glow):**
  - *Kiri atas:* Search bar (`Cari destinasi`, tinggi `44px`) + dropdown hasil (rute preset BRIN + Nominatim jika online).
  - *Kanan atas:* Compact status pill (Jam mono `14:06` + status koneksi ROS/GPS + Kompas heading `0° N`).
  - *Kiri bawah:* Destination/Route Card (nama rute, jarak `0.35 km`, estimasi `1 mnt`, tombol `Mulai` / `Batalkan` dengan dialog konfirmasi aman saat navigating).
  - *Kanan bawah:* Tombol `Center on Car`, `Fit Route`, dan tombol **E-Stop** (1-klik, `#DC2626`).

#### 2. Menu `Kamera` (Live RGB / Rosbag RGB)
- **Layout:** Halaman instrumental (padding `16×12px`, header card `56px` + nested frame `12px → 4px → 8px`).
- **Header kanan:** Sumber aktif (`ZED 2i RGB` / `Rosbag RGB`), resolusi & FPS mono (`640×360 · 10.0 Hz`), serta toggle sumber saat Live.
- **Konten utama:** Tekstur GPU `wgpu` zero-copy menampilkan frame RGB terbaru (dengan opsional overlay tipis 2D bbox hasil YOLO11-seg yang bisa di-toggle on/off — sangat berguna untuk debugging persepsi di lapangan!).
- **Bawah (saat Rosbag):** `PlaybackBar` kompak.

#### 3. Menu `LiDAR 3D` (Momen Utama #1 — Full GPU `wgpu` 3D Viewport)
- **Layout:** Halaman instrumental (header `56px` + full-bleed nested frame `12px → 8px` dengan MSAA 4x).
- **Header kanan:**
  - **Signature Pill:** Live Pipeline Telemetry (`10.0 Hz · 34 ms · 28.4k pts`).
  - Segmented POV toggle: **`BEV | 3D`** + tombol **`Reset POV`**.
  - Layer toggles kompak: **`Box 3D`**, **`Path`**, **`Rings`**.
- **Isi Viewport 3D (`veptron-render` WGSL Shaders):**
  - Point cloud LiDAR 360° 6 kelas (`Unknown`, `Road`, `Vegetation`, `Building`, `Vehicle`, `Person`) — diwarnai langsung di vertex shader.
  - Model 3D **MEVI Ego Car** dimuat langsung dari `assets/models/car_model.glb` (tanpa WebView2, tanpa snapshot hack, dengan bayangan lembut di Light Mode).
  - **Solid Shaded 3D Bounding Boxes** (flat directional shading per sisi + wireframe tepi halus) untuk tiap objek dari `CausalTracker3D`, lengkap dengan proyeksi label/badge kompak di overlay `egui` (`Mobil #12 · 8.4m`, `Orang #4 · 5.1m`).
  - **Path Ribbon:** Mission waypoint (jika rute Peta aktif) atau Predicted Kinematic Path (dari `steering_angle` + `velocity`).
  - **Cincin Jarak & Grid Tanah:** Cincin `5m / 10m / 15m / 20m / 30m` pada mode BEV (otomatis disembunyikan di mode 3D Chase POV, mengikuti desain Flutter lama).
  - **Interaksi Kamera:** Left-drag orbit, right-drag pan, scroll zoom smooth (0 rebuilding widget!).
- **Overlay sudut:** Legenda 6 kelas kompak di kiri-bawah + status peringatan `STALE` bila data berhenti > 3 detik + `PlaybackBar` bila mode Rosbag.

#### 4. Menu `Data` (Momen Utama #2 — Telemetri & CSV Recorder)
- **Layout:** Header `56px` (dengan tab switcher 3 tampilan: `Trajectory`, `Steering & CTE`, `Control & IMU`) → 1 baris **4 Stat Cards kompak** (`Speed`, `Steering`, `CTE`, `Nearest Obstacle` — angka mono tabular murni, tanpa sparkline hiasan) → **Grid Asimetris `2 : 1`**:
  - *Kiri (2/3 lebar):* **Chart Utama** (`egui_plot` dengan grid muted, label mono, 1 aksen dominan):
    - Tab 1 (`Trajectory`): Plot 2D XY posisi kendaraan vs jalur referensi.
    - Tab 2 (`Steering & CTE`): Grafik time-series *Steering Angle* & *Cross-Track Error* (ring buffer 600 sampel).
    - Tab 3 (`Control & IMU`): Grafik *Speed* vs *Target*, *Heading Error*, *CBF Barrier Value*, dan *IMU Roll/Pitch/Yaw*.
  - *Kanan (1/3 lebar):* Panel **CSV Data Recorder** (Mode: `Manual` / `Auto Goal` / `Continuous`, Rate: `2 / 4 / 10 / 20 Hz`, tombol `Record / Stop`, durasi & jumlah baris mono, lokasi simpan aman).

#### 5. Menu `Settings` (Sumber Data & Konfigurasi Persepsi Real-Time)
- **Layout:** Header tenang (`Settings` + subtitle + tombol `About` di kanan) → **2 Kolom Asimetris `5 : 6`**:
  - *Kolom Kiri (5/11) — Data Source:*
    - Segmented mode: **`Live Vehicle`** vs **`Direct Rosbag`**.
    - Jika `Live`: input ROS Bridge URL (`ws://...`), toggle `Native ROS1 TCPROS (Linux/Jetson)`, Camera MJPEG URL (`http://...`), tombol `Connect / Reconnect`, status dot koneksi & jumlah topik aktif.
    - Jika `Rosbag`: file picker `.bag` native (`rfd` crate), metadata bag otomatis (durasi, jumlah frame LiDAR/RGB, ukuran file), kontrol `Loop`, `Playback Speed (0.5x–2.0x)`, tombol **`Play / Stop`**.
  - *Kolom Kanan (6/11) — Real-Time Perception Engine:*
    - Pilihan profil AI: **`Balanced (Jetson)`**, **`Ultra-Lite`**, **`High-Accuracy`**.
    - Pilihan akselerator: `Auto (TensorRT → CUDA → DirectML → CPU)` + tampilan status EP yang sedang aktif.
    - Monitor performa real-time (angka mono tabular, tanpa animasi berlebihan): Latensi per tahap (`Sync`, `YOLO`, `CenterPoint`, `Fusion`, `LiDAR Seg`, `Total ms`), `FPS`, estimasi penggunaan RAM & status model ONNX/TRT (dengan tombol cek/verifikasi berkas model).

---

## 4. Roadmap Implementasi Bertahap (Milestone 0 → Milestone 6)

Setiap milestone dirancang agar **terverifikasi secara independen** di Windows sebelum melangkah ke tahap berikutnya, dan siap dikompilasi ke Jetson Xavier NX pada tahap akhir.

### Milestone 0 — Inisialisasi Workspace, Toolchain & Migrasi Aset
- Pasang komponen `rustup component add clippy rustfmt`.
- Buat `Cargo.toml` root workspace (8 crates) lengkap dengan `[workspace.lints]` ketat (`unsafe_code = "forbid"`, `unwrap/expect/panic = "deny"`) dan `[profile.release]`.
- Salin aset esensial dari proyek lama ke workspace baru:
  - `assets/models/car_model.glb`
  - `assets/maps/internal_route.geojson`, `assets/maps/brin_waypoint_mission.json`
  - `config/rig_extrinsics.json`
  - Unduh/bundel font offline `DM Sans` + `JetBrains Mono` ke `assets/fonts/` dan ikon Lucide SVG terpilih ke `assets/icons/lucide/`.
- **Gate:** `cargo check --workspace` hijau dengan 0 warning.

### Milestone 1 — `veptron-core` & `veptron-bag` (Fondasi Domain & Zero-Disk Bag Streamer)
- Implementasi domain models di `veptron-core`: `LidarScanRaw`, `RgbFrame`, `DepthFrame`, `LidarPointGpu`, `TrackedObject3D`, `LidarSceneFrame`, `TelemetrySnapshot`, `AppCommand`, `SafetyStateMachine`, `CausalSyncBuffer`, `KinematicPathPredictor`, `MissionWaypointProjector`, `CsvRecord` (19 kolom).
- Implementasi streaming reader di `veptron-bag`:
  - Membaca indeks & chunk `.bag` v2.0 (LZ4 & raw) **tanpa mengekstrak ke disk**.
  - Dekoder biner ROS1 in-memory untuk `PointCloud2`, `sensor_msgs/Image`, `CameraInfo`, `Imu`, `Odometry`, `Float32/Float64`.
  - Mendukung Play, Pause, Loop, Playback Rate (`0.5x–2.0x`), dan Seek berbasis `ChunkMeta`.
- **Gate:** Unit tests + test streaming langsung pada berkas `Rosbag_Rute_02.bag` / `Rosbag_Rute_03.bag` memverifikasi RAM tetap konstan `< 80 MB` dan **0 file ditulis ke disk**.

### Milestone 2 — `veptron-perception` (Engine Persepsi Kausal Real-Time 10 Hz)
- Porting & refactor engine dari `pipeline/rust_pipeline` ke `veptron-perception` (100% zero-disk & zero `unwrap()`):
  - `ort` session manager dengan prioritas `TensorRT FP16` (Linux Jetson) → `CUDA` → `DirectML` (Windows) → `CPU`.
  - `YoloSegEngine` in-memory (`&RgbFrame` → letterbox scratch buffer → `Det2D` + mask).
  - `CenterPointEngine` + `SweepDensifier` (5-sweep) + stride keyframe & SE(2) odom propagation.
  - `lshape` (Zhang-2017) + `geometry_3d` + `CausalTracker3D::update_with_coast`.
  - `FastLidarSegmenter` (gabungan Fase 4 + Fase 5 online leveling + fast ground fit + GPU packing).
- **Gate:** Benchmark throughput & latensi real-time pada stream rosbag di Windows; validasi 0 `NaN`, 0 disk write, dan profil `Ultra-Lite` / `Balanced` / `High-Accuracy`.

### Milestone 3 — `veptron-render` (Native GPU 3D Engine dengan `wgpu`)
- Bangun renderer `wgpu` terintegrasi dengan `egui_wgpu::CallbackTrait` (MSAA 4x + Depth32Float):
  - Shader & pipeline **LiDAR Point Cloud** (persistent vertex buffer, 6-class color uniform, adaptive point size).
  - Shader & pipeline **Ego Car `.glb`** (loader `gltf`, studio-clay Blinn-Phong shading, bayangan lembut di Light Mode).
  - Shader & pipeline **3D Bounding Box** (instanced solid shaded faces + crisp edge wireframe).
  - Shader & pipeline **Ground Grid, Distance Rings & Path Ribbon** (dinamis mengikuti tema Light/Dark).
  - **Orbit & Chase Camera Controller** (preset `BEV`, `3D`, `Reset POV`, smooth damping, fit-to-bottom `-5m` rear cutoff).
- **Gate:** Demo interaktif 60 FPS menampilkan stream LiDAR 3D + 3D bbox + ego car MEVI di Windows dengan RAM `< 200 MB`.

### Milestone 4 — `veptron-ui` (Unslop Design System, Shell 84px & 5 Halaman)
- Bangun `ThemeTokens` (Ink Light & Dark), font loader offline, Lucide SVG icon atlas, dan seluruh komponen HMI reusable.
- Implementasi 5 halaman lengkap:
  1. `Settings` (Live vs Direct Rosbag + Real-Time Perception Monitor + About dialog).
  2. `LiDAR 3D` (3D GPU Viewport + Signature Telemetry Pill + POV/Layer controls + Legend + PlaybackBar + Stale overlay).
  3. `Kamera` (GPU texture RGB stream + optional 2D YOLO overlay toggle + PlaybackBar).
  4. `Data` (4 Stat Cards + 3 Tab Charts `egui_plot` + CSV Recorder panel).
  5. `Peta` (`walkers` OSM + offline BRIN GeoJSON + search + route card + kompas + E-Stop).
- **Gate:** Audit menyeluruh memakai checklist `.agents/skills/unslop/SKILL.md` di Light & Dark Mode pada `1280×720` dan `1920×1080`.

### Milestone 5 — `veptron-transport`, `veptron-storage` & Integrasi `veptron-app`
- `veptron-transport`: `RosbridgeLiveSource` (WS async Tokio, auto-reconnect backoff, stale watchdog 3 detik, publish commands & E-Stop latch), `MjpegClient` (selective upload saat halaman Kamera aktif), `RoutingClient` (offline BRIN fallback + OSRM/Nominatim opsional), dan modul feature-gated `NativeRos1Source` (TCPROS untuk Jetson Linux).
- `veptron-storage`: Konfigurasi TOML persisten, `CsvRecorder` async buffered 19 kolom, rolling log `tracing`.
- Wiring penuh di `veptron-app` + uji integrasi end-to-end dengan mock server & rosbag nyata.

### Milestone 6 — Optimasi, Cross-Build & Deployment Guide NVIDIA Jetson Xavier NX
- Pengujian profil memori & FPS jangka panjang (uji ketahanan 30–60 menit loop rosbag untuk membuktikan **0 memory leak / $O(1)$ RAM**).
- Skrip build & konfigurasi JetPack 5.1.x / L4T R35.x (ONNX Runtime TensorRT FP16 engine warm-up cache, Vulkan driver check, systemd/desktop launcher kabin).
- Audit final `cargo clippy --workspace --all-targets`, `cargo test --workspace`, dan `cargo fmt --check`.
