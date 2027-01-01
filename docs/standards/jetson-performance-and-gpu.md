# Standar Performa, Memori & GPU — Target NVIDIA Jetson Xavier NX

Dokumen ini menetapkan aturan performa untuk **VEPTRON Dashboard + Real-Time Perception Engine (Rust)** di **NVIDIA Jetson Xavier NX**.

---

## 1. Profil Hardware Target (Jetson Xavier NX)

- **CPU:** 6-core NVIDIA Carmel ARMv8.2 (`aarch64-unknown-linux-gnu`)
- **GPU:** 384-core NVIDIA Volta + **48 Tensor Cores** (Vulkan 1.2+, GLES 3.2, CUDA, TensorRT FP16/INT8)
- **RAM:** **8 GB LPDDR4x Unified RAM** (dibagi OS, ROS/CBF, AI Perception, dan Dashboard GUI+3D)

---

## 2. Anggaran Sumber Daya Total (Dashboard + Real-Time Perception)

| Komponen | Target Latensi / FPS | Target RAM (RSS + GPU Unified) | Target CPU |
| :--- | :--- | :--- | :--- |
| **Dashboard UI + `wgpu` 3D LiDAR** | `60 FPS` (`< 16.6 ms`, on-demand pada Settings) | `< 150 MB` idle, `< 260 MB` aktif | `< 15%` (≤ 1 core) |
| **Direct `.bag` Streamer (In-Memory)** | Real-time `0.5x–2.0x` | `< 60 MB` (sliding chunk buffer, konstan walau `.bag` > 10 GB) | `< 8%` |
| **Perception AI (`Balanced`: YOLO11s-seg FP16 + CenterPoint Base stride 3)** | **`30–45 ms/frame`** (`10 Hz` LiDAR = budget `100 ms`) | `~1.2–1.6 GB` (ORT TensorRT/CUDA workspace) | `< 35%` |
| **Total Aplikasi Terpadu (VEPTRON Rust)** | **10 Hz Perception + 60 FPS UI** | **`< 2.0 GB`** (sisa > 5.5 GB aman untuk OS + ROS + CBF) | **`< 55%`** |

---

## 3. Aturan Rendering GPU (`wgpu` + MSAA 4x)

1. **Backend Cross-Platform:**
   - Windows (Dev): `DX12 | VULKAN`
   - Jetson Linux (Prod): `VULKAN | GL` (prioritas Vulkan pada Volta GPU)
2. **LiDAR 3D Point Cloud Renderer:**
   - Dilarang proyeksi 3D→2D di CPU. Kirim `LidarPointGpu` (`#[repr(C)]`, `bytemuck::Pod`: `pos: [f32; 3]`, `class_id: u32`, total 16 byte/titik) langsung ke persistent `wgpu::Buffer` via `queue.write_buffer`.
   - Warna 6 kelas diambil dari uniform array di vertex shader — pergantian tema Light/Dark atau palet warna **zero buffer re-upload**.
   - Render solid shaded 3D bounding box (flat normal shading per sisi) + ego model `car_model.glb` via **GPU instancing** & depth buffer (`Depth32Float`) dengan MSAA 4x agar tampilan halus seperti renderer 3D modern.
3. **Zero-Allocation Hot Path & Selective Texture Upload:**
   - Pre-allocate GPU buffers (kapasitas default 100.000 titik LiDAR = 1.6 MB) dan CPU scratch buffers di `FastLidarSegmenter`.
   - Upload tekstur kamera RGB ke `wgpu::Texture` **hanya saat halaman `Kamera` sedang aktif** (hemat memory bandwidth saat user melihat `LiDAR 3D` atau `Peta`).
   - Adaptive repaint: saat halaman `Settings` aktif dan tidak ada perubahan state/input, UI tidur (0% GPU spin).

---

## 4. Optimasi Inferensi AI di Jetson Xavier NX (`ort`)

1. **Execution Provider Priority:**
   - Linux ARM64 (Jetson): `TensorRT (FP16, engine cache di ~/.cache/veptron/trt/)` → `CUDA` → `CPU`.
   - Windows Dev: `CUDA` → `DirectML` → `CPU`.
2. **Zero Disk Image Decoding:**
   - `YoloSegEngine` menerima `&RgbFrame` langsung di RAM (dari ROS/MJPEG atau `.bag` chunk), melakukan letterbox resize ke scratch buffer `384×640` tanpa pernah menulis/membaca PNG dari disk.
3. **CenterPoint Stride + Ego-Odom Propagation:**
   - Menjalankan CenterPoint 360° setiap `stride = 3` frame (~3.3 Hz) + propagasi SE(2) eksak & Zhang-2017 L-Shape refinement pada setiap frame 10 Hz + `CausalTracker3D::update_with_coast` — memangkas beban GPU ~65% tanpa kedip bounding box.
4. **Fast Causal LiDAR Segmentation:**
   - Mengganti 400-iterasi RANSAC acak & batch 24-frame ground leveling dengan **Online `LevelTransform` EMA** + **Concentric Fast Ground Fit** (scratch buffer reusable) untuk menurunkan waktu Fase 4+5 dari ~20 ms menjadi `< 5 ms`.

---

## 5. Profil Kompilasi Release

```toml
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = "symbols"
panic = "abort"
```
Prioritaskan dependensi pure-Rust (`rustls`, `lz4_flex`, `gltf`, `wgpu`, `tungstenite`) agar mudah dikompilasi di Windows maupun `aarch64-unknown-linux-gnu` di Jetson Xavier NX.
