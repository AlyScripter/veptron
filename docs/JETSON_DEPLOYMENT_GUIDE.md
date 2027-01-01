# Panduan Deployment NVIDIA Jetson Xavier NX (JetPack 5.1.x / L4T R35.x)

Dokumen ini merangkum langkah kompilasi, optimasi TensorRT FP16, verifikasi Vulkan, dan operasional kabin **VEPTRON Autonomous Cockpit (Rust)** pada **NVIDIA Jetson Xavier NX** (`aarch64-unknown-linux-gnu`, 6-core Carmel ARMv8.2, 384-core Volta GPU + 48 Tensor Cores, 8 GB Unified RAM).

---

## 1. Prasyarat Sistem pada Jetson Xavier NX

Pastikan perangkat menjalankan **JetPack 5.1.x (L4T R35.x, Ubuntu 20.04)** dengan CUDA 11.4, TensorRT 8.5+, dan driver Vulkan NVIDIA aktif:

```bash
sudo apt-get update && sudo apt-get install -y \
  build-essential pkg-config cmake \
  libx11-dev libxi-dev libxrandr-dev libxcursor-dev libxkbcommon-dev \
  libwayland-dev libgtk-3-dev \
  vulkan-tools libvulkan-dev mesa-vulkan-drivers

# Verifikasi GPU Volta terdeteksi Vulkan
vulkaninfo --summary | grep -E "deviceName|apiVersion"
```

Pasang Rust toolchain (`1.85+` / terbaru) jika belum terpasang:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
```

---

## 2. Kompilasi Release Native di Jetson Xavier NX

Kompilasi langsung di Jetson direkomendasikan agar linking `libvulkan`, `libnvinfer` (TensorRT), dan `libcuda` cocok 100% dengan JetPack lokal:

```bash
chmod +x deploy/jetson/build_jetson.sh deploy/jetson/warmup_trt_cache.sh
./deploy/jetson/build_jetson.sh
```

Skrip di atas mengeksekusi:
- `cargo build --release -p veptron-app --features jetson-trt` (profil release: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`).
- Mengemas hasil bundle mandiri di `dist/jetson-aarch64/`:
  - `veptron` (binary tunggal, font DM Sans + JetBrains Mono, 29 ikon Lucide SVG, dan peta offline BRIN sudah ter-embed di dalam binary)
  - `assets/models/mevi3d.glb` (1.65 MB, 42k segitiga glTF 2.0 standar tanpa Draco)
  - `config/rig_extrinsics.json`

---

## 3. Penyiapan Model ONNX & Cache TensorRT FP16

Salin model ONNX ke folder `models/` di dalam bundle:

```text
dist/jetson-aarch64/models/
├── yolo11s-seg.onnx                       # Profil Balanced (default Jetson)
├── yolo11n-seg.onnx                       # Opsional profil Ultra-lite
├── yolo11l-seg.onnx                       # Opsional profil High accuracy
└── centerpoint_base/
    └── pts_backbone_neck_head.onnx        # CenterPoint 3D keyframe stride 3
```

Aktifkan mode daya optimal Jetson dan siapkan cache engine TensorRT FP16 (hanya sekali sebelum uji lapangan):

```bash
sudo nvpmodel -m 8        # Mode 20W 6-core
sudo jetson_clocks        # Kunci frekuensi CPU/GPU/EMC stabil
./deploy/jetson/warmup_trt_cache.sh ./dist/jetson-aarch64/models
```

> **Catatan:** Pada peluncuran pertama dengan `--features jetson-trt`, TensorRT membangun engine plan FP16 ke `~/.cache/veptron/trt/` (~2–4 menit, sekali saja). Peluncuran berikutnya memuat engine dalam `< 3 detik`. Jika folder model kosong, aplikasi tetap berjalan aman dalam mode *geometric fallback* tanpa crash.

---

## 4. Instalasi Service Kabin (`systemd` & Desktop Launcher)

```bash
mkdir -p "$HOME/veptron"
cp -r dist/jetson-aarch64/* "$HOME/veptron/"

# Pasang systemd user service (dengan MemoryMax=3G agar > 5 GB RAM lega untuk ROS & CBF)
mkdir -p "$HOME/.config/systemd/user"
cp deploy/jetson/veptron-cockpit.service "$HOME/.config/systemd/user/"
systemctl --user daemon-reload
systemctl --user enable --now veptron-cockpit.service

# Pasang ikon launcher desktop kabin
mkdir -p "$HOME/.local/share/applications"
cp deploy/jetson/veptron-cockpit.desktop "$HOME/.local/share/applications/"
```

---

## 5. Profil Operasional & Checklist Keselamatan Lapangan

| Mode | Sumber Data | Pengaturan Direkomendasikan | Target Performa Jetson |
| :--- | :--- | :--- | :--- |
| **Live Vehicle** | `rosbridge_websocket` (`ws://<host>:9090`) + MJPEG (`:8080`) | Profil **`Balanced (Jetson)`**, `CenterPoint stride = 3` | `< 45 ms/frame` @ 10 Hz LiDAR, `60 FPS` UI, RAM `< 2.0 GB` |
| **Direct Rosbag** | File `.bag` v2.0 langsung (zero disk extraction) | Speed `0.5x–2.0x`, `Loop` sesuai uji | RAM konstan $O(1)$, **0 file sementara ditulis ke disk** |
| **Ultra-Lite / Hemat Daya** | Live atau Rosbag | Profil **`Ultra-lite`** (YOLO11n + geometric LiDAR) | `< 15 ms/frame`, RAM `< 600 MB` |

**Checklist Sebelum Uji Jalan:**
1. Pastikan indikator `LiDAR 3D` menampilkan `10.0 Hz · < 50 ms · Live` (hijau).
2. Verifikasi tombol **Emergency Stop** di halaman `Peta` mengirim `true` ke `/cbf/emergency_stop` secara instan tanpa modal.
3. Uji pemutusan kabel/node: setelah `> 3.0 detik`, layar wajib menampilkan banner **`Sensor stream stale`** dan mengosongkan bounding box/point cloud basi.
4. Pastikan rekaman CSV (halaman `Data`) hanya aktif saat dibutuhkan; file tersimpan di `recordings/veptron_telemetry_<UTC>.csv` (skema 19 kolom).
