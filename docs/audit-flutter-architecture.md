# Audit Teknis Proyek Eksisting (`dashboard-veptron`) & Keputusan Migrasi ke Rust

Dokumen ini merangkum hasil audit menyeluruh terhadap proyek Flutter eksisting di `D:\KULIAH SMT 7\MAGANG\dashboard-veptron` sebagai landasan teknis sebelum merancang ulang **VEPTRON Dashboard versi Rust** untuk target deployment **NVIDIA Jetson Xavier NX**.

---

## 1. Peta Arsitektur Sistem Eksisting

Proyek eksisting menggunakan arsitektur **4 lapis** dengan pipeline pemrosesan *hybrid* (Python dan Rust):

```text
[1. Hardware & Sensor MEVI]
  LiDAR 3D (Velodyne) + 2D (Hokuyo /scan) • ZED 2i Stereo (RGB+Depth) • IMU Witmotion 9-DoF • RTK-GPS Emlid • Odometri
                                        │
        ┌───────────────────────────────┴───────────────────────────────┐
        ▼                                                               ▼
[2A. Live ROS Noetic Nodes]                             [2B. Offline Rosbag Pipeline (Fase 1–9)]
  cbf_navigation_ros.py / stanley                         ├─ Engine Python: run_pipeline.py (PyTorch, YOLO11, SegFormer)
  imuusb0.py, lidarnode_w.py                              └─ Engine Rust: pipeline/rust_pipeline (8 crates, ORT + Rayon)
        │                                                               │
        │                                               [Fase 10: fase10_stream.py]
        │                                                 roslibpy + ThreadingHTTPServer MJPEG (:8080)
        └───────────────────────────────┬───────────────────────────────┘
                                        ▼
[3. Middleware ROS Noetic]
  rosbridge_websocket (:9090, JSON over WebSocket)  +  web_video_server / MJPEG (:8080)
                                        │
                                        ▼
[4. Dashboard App — Flutter (dashboard-veptron)]
  7 Halaman: Peta • Kamera • Depth 3D • LiDAR 3D BEV • Data • BEV • Settings
```

### Fakta Penting dari Pipeline Rust yang Sudah Ada
Di dalam `dashboard-veptron/pipeline/rust_pipeline/`, Anda **sudah memiliki fondasi Rust workspace yang sangat solid** (8 crates):
- `veptron-common`: `Checker`, `Paths`, `npy` loader, `mask_cache`, `ort_env`, `telemetry` (`@@PIPELINE_EVENT@@`).
- `veptron-bag`, `veptron-calib-wp`, `veptron-perception`, `veptron-lidar-seg`, `veptron-camera-seg`, `veptron-road-bev`, `veptron-cli`.
- Artinya: struktur kontrak data Fase 1–9 sudah mapan di ekosistem Rust; yang belum berbasis Rust adalah **Dashboard UI/3D Renderer** dan **Fase 10 Playback Streamer**.

---

## 2. Inventaris Tampilan (7 Halaman) & Pola UI Eksisting

Shell utama (`lib/ui/core/layout/dashboard_layout.dart`) menggunakan **`SideNavRail` vertikal selebar `84px`** di sisi kiri (dengan tombol toggle **Light/Dark Mode** di bagian bawah) yang menukar konten 7 halaman:

| # | Menu (`SideNavRail`) | File Sumber Utama | Fitur & Elemen Visual Utama |
| :- | :--- | :--- | :--- |
| 1 | **Peta** (`maps`) | `navigation_page.dart`, `navigation_widget.dart`, `navigation_cubit.dart` | Peta interaktif OSM (`flutter_map`), rute internal BRIN (`internal_route.geojson` & `brin_waypoint_mission.json`), OSRM/ORS routing + Nominatim search, kartu destinasi bawah-kiri, widget jam & cuaca kanan-atas, HUD kompas/heading, kontrol Center/Fit Route, konfirmasi batal navigasi. |
| 2 | **Kamera** (`camera`) | `camera_page.dart`, `zed_camera_stream_widget.dart` | Stream HTTP MJPEG kamera ZED 2i (`/zed2i/zed_node/left/image_rect_color` di `:8080`) + toggle sumber ROS vs USB webcam lokal, header instrumental `56px`. |
| 3 | **Depth 3D** (`depth3d`) | `depth_3d_page.dart`, `depth_3d_point_cloud_view.dart` (1.789 LOC) | Point cloud RGB-D `/bev/camcloud` terfusi dengan 3D bounding box `/bev/frame` & waypoint. 3 mode warna (`RGB`, `Semantic`, `Height`), toggle layer (`CamCloud`, `Box 3D`, `WP`), preset POV `BEV \| 3D` + Reset POV, auto-clear stale cache (3 detik). |
| 4 | **LiDAR 3D BEV** (`lidar`) | `lidar_bev_page.dart`, `bev_point_cloud_view.dart` (2.250 LOC) | Point cloud LiDAR 360° 6 kelas (`Unknown`, `Road`, `Vegetation`, `Building`, `Vehicle`, `Person`), solid 3D shaded bounding box + floating icon/ID badge, ego car 3D (rotasi mengikuti waypoint + EMA smoothing), preset `BEV \| 3D` + jarak cincin, banner HUD navigasi. |
| 5 | **Data** (`data`) | `data_page.dart`, `data_recorder_service.dart` | 3 slide (`Trajectory Planning`, `Steering & CTE Analysis`, `Control System Status`), grafik real-time (`fl_chart`: Speed, Steering, CTE, IMU), metric cards (Speed, Distance, Nearest Obstacle, Battery), CSV Recorder (Manual / Auto Goal / Continuous pada 2–20 Hz). |
| 6 | **BEV** (`bev`) | `bev_page.dart`, `perspective_bev_3d_widget.dart` (1.609 LOC) | Full-bleed 3D ADAS Driving View: poligon jalan dinamis `/bev/scene` v4, koridor waypoint bercahaya, 3D ego car MEVI + 3D objek lalu lintas (SUV/Motor/Pedestrian), scenario switcher (1–5 & Auto), Speedometer + Navigation HUD (top-center), Battery/Range card (top-left), Gear PRND vertical rail (left), Lamp/Engine/Hazard rail (right), Voice Navigation. |
| 7 | **Settings** (`settings`) | `settings_page.dart`, `data_source_section.dart`, `rosbag_pipeline_section.dart` | Layout 2 kolom asimetris (`5:6`): kiri = Data Source (`Live` vs `Rosbag`, WS URL, Camera IP, Play/Stop, Loop, Speed `0.5x–2.0x`, Reconnect); kanan = Rosbag Pipeline Runner 11 fase (pilih engine `Python` vs `Rust`, profil `Standard` vs `Lite`, progress & profiling CPU/RAM/GPU/VRAM per fase) + dialog About. |

---

## 3. Ringkasan Struktur Data & Kontrak Komunikasi

Kontrak wire-level berikut **wajib dijaga kompatibilitasnya** pada versi Rust:

1. **`/bev/frame` (`std_msgs/String`, JSON — Fase 5):**
   - `idx: usize`, `t: f64`
   - `pts: Vec<[f32; 4]>` → `[x, y, z, class_id]` (LiDAR frame: `+x` depan, `+y` kiri, `+z` atas, sudah leveled ke `z = 0`).
   - `obj: Vec<DetectedObject>` → `{id, cls, cx, cy, cz, l, w, h, yaw, ...}` + sumber `L`/`D`.
   - `wp: Vec<[f32; 2]>` → titik waypoint dalam ego-frame.
2. **`/bev/camcloud` (`std_msgs/String`, JSON v1 + Base64 — Fase 6b):**
   - `{"sv": 1, "i": idx, "t": t, "n": count, "fmt": "xyz16_rgb8_cls8", "u": 0.01, "p": "<base64>"}`
   - Layout biner `p`: `n * 10` byte little-endian per titik: `x: i16`, `y: i16`, `z: i16` (dikalikan `u = 0.01` m), `r: u8`, `g: u8`, `b: u8`, `cls: u8` (`0, 1, 4, 5`). Maksimum ~20.000 titik (`<= 250 KB`).
3. **`/bev/scene` (`std_msgs/String`, JSON v4 — Fase 9):**
   - Urutan kunci ketat: `("sv", "i", "t", "pose", "road", "e", "o", "wp")`, `sv == 4`, `o == []`, `wp == []`.
   - `road`: `Option<RoadRecordV4>` (`p` poligon luar, `h` lubang rintangan, `hp`, `q` kualitas/bukti, `ir`). Jika `null`, klien mempertahankan poligon terakhir.
4. **One-Shot Metadata:**
   - `/bev/class_color_map`: map `0..5` (`Unknown`, `Road`, `Vegetation`, `Building`, `Vehicle`, `Person`).
   - `/bev/object_style`: label & hex color HMI (`Car/Mobil`, `Truck/Truk`, `Bus`, `Motorcycle/Motor`, `Bicycle/Sepeda`, `Person/Orang`, `Obstacle/Halangan`).
5. **Telemetri & Kontrol ROS:**
   - Subscribe: `/latitude`, `/longitude`, `/velocity`, `/scan`, `/velodyne_points`, `/steering_angle`, `/yaw`, `/yaw_imu`, `/yaw_gps`, `/cte`, `/cbf_value`, `/boundary_dist`, `/cbf_correction`, `/cbf_active`, `/heading_error`, `/total_error`, `/obstacle_distance`, `/obstacle_position`, `/wp_index`, `/navigation_status`, `/trip_status`, `/sensor/imu`, `/imu`, `/0dataz`, `/vehicle/{speed,distance,nearest,imu_yaw,gps}`.
   - Publish: `/destination_coordinate`, `/destination_lat`, `/destination_lon`, `/waypoints_array`, `/trip_data`, `/navigation_command`, `/cbf/target_waypoint`, `/cbf/emergency_stop`, `/vehicle/control_mode`, `/vehicle/gear_command`.
6. **CSV Recording Schema (19 Kolom):**
   - `timestamp,latitude,longitude,speed_kmh,steering_angle_deg,imu_yaw_deg,imu_pitch_deg,imu_roll_deg,accel_x,accel_y,accel_z,nearest_obstacle_m,cte_m,heading_error_deg,lidar_min_m,lidar_max_m,lidar_point_count,obstacle_position,lidar_ranges`
7. **Pipeline Event Stream (`stdout`):**
   - Baris berawalan `@@PIPELINE_EVENT@@ ` diikuti JSON (`pipeline_start`, `phase_start`, `phase_progress`, `phase_done`, `phase_error`, `pipeline_done`).

---

## 4. Temuan Kritis (Audit Software Engineering)

| Aspek | Temuan Konkret di `dashboard-veptron` | Dampak di NVIDIA Jetson Xavier NX | Solusi di Arsitektur Rust |
| :--- | :--- | :--- | :--- |
| **Rendering 3D & Point Cloud** | `BevPointCloudView` (2.250 LOC) & `Depth3dPointCloudView` (1.789 LOC) melakukan proyeksi 3D→2D di **CPU Dart** lalu menggambar ke 2D `Canvas`. `AdasMeshService` menanam **20.527 baris** array float mesh di source code Dart dan merasterisasinya di CPU! | CPU bottleneck parah di ARM Carmel, frame drop saat 20k titik + deteksi AI berjalan bersamaan. | Rendering GPU-native langsung memakai **`wgpu`** (Vulkan/GLES pada Volta GPU), muat `.glb` langsung ke GPU buffer, zero CPU rasterization. |
| **3D Model Ego Car Fragmented** | `Car3DViewerWidget` memecah 3 implementasi: Windows pakai `webview_windows` (Chromium WebView2 + `shelf` HTTP localhost + trik snapshot PNG untuk menghemat ratusan MB RAM), Linux/ARM64 jatuh ke `flutter_cube` (OBJ tanpa `cameraOrbit`). | Inkonsistensi visual Windows vs Jetson; WebView/Chromium menghabiskan ratusan MB unified RAM di Jetson 8 GB. | Satu renderer 3D `wgpu` + loader `gltf` tunggal yang identik 100% di Windows dan Jetson Linux. |
| **Arsitektur & State** | Campuran 4 pola state (`RosService` singleton 2.438 LOC, `ChangeNotifier`, `ValueNotifier`, `Cubit`); `service_locator.dart` malah berisi `LocationService` dengan `BuildContext` & `print()`; dead code ratusan baris; duplikasi `advertise` ROS di `ros_service.dart`. | Sulit dirawat, memory leak subscription, rebuild UI berlebihan (`setState()` tiap paket LiDAR di `DataPage`), untyped `Map<String, dynamic>`. | Multi-crate Cargo workspace dengan Dependency Injection eksplisit, strongly-typed structs (`serde`), bounded watch channels. |
| **Konsistensi UI** | Banyak warna (`0xFFF8FAFC`, `0xFF0C0F14`, dll.) ditulis ulang secara hardcode di tiap halaman (`LidarBevPage`, `Depth3dPage`, `CameraPage`, `SettingsPage`) sehingga sedikit melenceng antar halaman (`#F8FAFC` vs `#F5F7FA`, `#0C0F14` vs `#0B0D14`). | Drift visual antar halaman dan sulit memelihara tema Light/Dark secara konsisten. | Satu sumber `ThemeTokens` terpusat + komponen kartu/header/button reusable di crate `veptron-ui`. |
| **Keamanan (Security)** | 1) `VoiceNavigationService` menjalankan `powershell -Command "... '$escaped'"` (risiko command injection & Windows-only). 2) `RosbagPlayerService` memanggil `taskkill`/`powershell`/`bash -c`. 3) `.env` dibundel di `flutter.assets` (`pubspec.yaml`) dan `.env.example` memuat sisa token `MAPTILER_API_KEY`. | Celah keamanan shell injection, kebocoran API key di bundle distribusi, fitur suara mati total di Jetson Linux. | Larangan shell interpolation, `Command::new` dengan arg array + validasi path, native/abstraksi TTS per-OS, rahasia hanya lewat runtime env & 100% offline-safe. |
| **Safety & Reliabilitas** | `ApiKeys` melempar runtime `Exception` saat key kosong; tidak ada interlock state-machine pada kontrol gigi/mode; koneksi ROS memakai timer reconnect sederhana tanpa watchdog terpusat untuk semua panel. | Risiko crash di lapangan tanpa internet; data sensor basi (*stale*) bisa menyesatkan operator kendaraan otonom. | Zero panic (`Result` + fallback offline), watchdog stale 3 detik terpusat, safety interlock untuk kontrol kendaraan & E-Stop 1-klik. |

---

## 5. Analisis Pemilihan Framework Rust (Windows Dev → Jetson Xavier NX)

| Kandidat Stack | Performa GPU 3D (Volta ARM64) | Penggunaan RAM | Ekosistem Plotting, Map & 3D | Risiko & Catatan | Rekomendasi |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`eframe` (`egui`) + `wgpu` Custom 3D Callbacks** | **Sangat Tinggi** (Vulkan/GLES native di Volta; DX12/Vulkan di Windows; pola yang sama dipakai **Rerun.io** untuk LiDAR/RGB-D) | **Sangat Ringan** (~60–180 MB) | **Terbaik**: `egui_wgpu` (3D), `egui_plot` (telemetry charts), `walkers` (OSM tiles + offline cache), `gltf` (model 3D MEVI) | UI immediate-mode bisa terlihat seperti *dev tool* **jika** tidak dikunci dengan Design Token & custom styling ketat | **UTAMA (Direkomendasikan)** |
| **`Slint` + `wgpu` Render-to-Texture** | Tinggi (FemtoVG/Skia + `wgpu` texture) | Sangat Ringan (~50–150 MB) | Sedang (chart & map interaktif perlu dibangun lebih banyak dari nol) | Lisensi ganda (GPLv3 / Royalty-free dengan syarat atribusi / Komersial); integrasi interaksi orbit 3D butuh bridge tambahan | Alternatif 2 (Jika prioritas utama deklaratif HMI bergaya QML) |
| **`Iced` + `wgpu`** | Tinggi (`wgpu` Shader widget) | Ringan (~70–180 MB) | Terbatas (plotting ilmiah & map interaktif belum sematang ekosistem `egui`) | API sering mengalami breaking change antar rilis minor | Alternatif 3 |
| **`Tauri` (WebView + Three.js/WebGL)** | Buruk di Jetson ARM64 (WebKitGTK) | Berat (400 MB–1 GB+) | Sangat banyak (JS/TS) | WebKitGTK di ARM64 Linux terkenal bermasalah untuk WebGL real-time & memakan unified RAM | **DITOLAK** (bertentangan dengan tujuan migrasi dari Flutter/WebView) |
