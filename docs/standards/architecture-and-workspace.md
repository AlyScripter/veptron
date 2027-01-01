# Standar Arsitektur & Struktur Cargo Workspace

Dokumen ini mendefinisikan struktur crate, batas dependensi, model pemrosesan in-memory real-time, dan konkurensi untuk **VEPTRON Dashboard & Real-Time Perception (Rust)**.

---

## 1. Struktur Direktori Monorepo Workspace (8 Crates)

```text
veptron/
├── Cargo.toml                         # Workspace root, shared deps, strict lints, release profile
├── rustfmt.toml                       # Aturan pemformatan standar
├── GEMINI.md                          # Master engineering rules (auto-loaded)
├── .agents/skills/unslop/             # Design audit & anti-slop skill
├── docs/
│   ├── audit-flutter-architecture.md
│   ├── IMPLEMENTATION_PLAN.md
│   └── standards/
│       ├── architecture-and-workspace.md
│       ├── ui-design-system.md
│       ├── jetson-performance-and-gpu.md
│       └── security-safety-and-quality.md
├── config/
│   └── rig_extrinsics.json            # Kalibrasi ekstrinsik LiDAR -> ZED 2i
├── assets/
│   ├── fonts/                         # DM Sans (400/500/600) + JetBrains Mono (400/500)
│   ├── icons/lucide/                  # Ikon SVG Lucide terpilih (stroke 1.5)
│   ├── models/                        # car_model.glb (MEVI ego car)
│   └── maps/                          # internal_route.geojson, brin_waypoint_mission.json
└── crates/
    ├── veptron-core/                  # Domain models, coordinate math, sync types, ring buffers, safety FSM
    ├── veptron-bag/                   # Streaming ROS1 .bag v2.0 reader (in-memory, zero disk dump, seek/loop)
    ├── veptron-perception/            # 100% causal in-memory pipeline (Sync + YOLO11-seg + CenterPoint + L-Shape + Fast LiDAR Seg)
    ├── veptron-transport/             # Async rosbridge WS client, MJPEG stream decoder, OSRM/Nominatim client
    ├── veptron-storage/               # TOML AppConfig store, CSV 19-col buffered recorder, GeoJSON/mission loader
    ├── veptron-render/                # wgpu 3D LiDAR engine (6-class point cloud, shaded 3D boxes, MEVI .glb, path ribbon)
    ├── veptron-ui/                    # Unslop ThemeTokens (Ink Light/Dark), HMI components, SideNavRail (5 menus), 5 pages
    └── veptron-app/                   # Binary entry point, DI wiring, Tokio + Perception + eframe/wgpu runtime
```

---

## 2. Grafik Dependensi Ketat (Strict Acyclic DAG)

```text
veptron-app
 ├── veptron-ui
 │    ├── veptron-render ──► veptron-core
 │    └── veptron-core
 ├── veptron-perception ──► veptron-core
 ├── veptron-bag        ──► veptron-core
 ├── veptron-transport  ──► veptron-core
 ├── veptron-storage    ──► veptron-core
 └── veptron-core (ZERO UI / GPU / AI / Network / OS process dependencies)
```

### Aturan Batas Lapisan
1. **`veptron-core` murni & deterministik:** Tidak boleh bergantung pada `eframe`, `egui`, `wgpu`, `ort`, `tokio`, atau `reqwest`. Seluruh contract test dan safety state-machine test berjalan di sini dalam milidetik.
2. **`veptron-ui` murni presentasi:** Dilarang melakukan I/O, inferensi AI, atau disk write di dalam fungsi render UI. UI hanya membaca snapshot `Arc<T>` terbaru dan mengirim enum `AppCommand` lewat bounded channel.
3. **`veptron-perception` zero-disk:** Semua input frame (`RgbFrame`, `DepthFrame`, `LidarScanRaw`, `OdomPose`) masuk lewat memori (`&[u8]` / `&[f32]`), dan seluruh output (`LidarSceneFrame`) keluar lewat `Arc<LidarSceneFrame>` ke channel tanpa menyentuh file system.
4. **Unified Ingestion Trait (`SensorSource`):** Baik `LiveRosSource` (`veptron-transport`) maupun `DirectBagSource` (`veptron-bag`) memancarkan stream `SensorPacket` yang identik ke `CausalSynchronizer` → `RealtimePerceptionEngine`.

---

## 3. Model Konkurensi 4-Thread-Domain (Zero Freeze, O(1) Memory)

```text
[1. Source Thread / Tokio I/O]
   Live ROS (WS + MJPEG)  ATAU  Direct .bag Streamer (LZ4 chunk on-the-fly)
        │  (bounded channel, drop-oldest)
        ▼
[2. Causal Sync + Perception Worker (Dedicated Thread + Rayon + ORT GPU)]
   Approx-Time Sync (±50ms) -> LevelTransform -> YOLO11s-seg (FP16) + CenterPoint (stride 3)
   -> L-Shape + CausalTracker3D -> Fast Geometric LiDAR Seg (6 kelas)
        │  tokio::sync::watch<Arc<LidarSceneFrame>>  (zero-copy, drop-oldest)
        │  tokio::sync::watch<Arc<RgbFrame>>
        │  tokio::sync::watch<TelemetrySnapshot>
        ▼
[3. Main UI + GPU Render Thread (eframe / egui + wgpu @ 60 FPS)]
   SideNavRail (5 Menu): Peta • Kamera • LiDAR 3D • Data • Settings
        │  bounded MPSC (cap=64) AppCommand
        ▼
[4. Storage / Command Worker (Tokio)]
   CSV 19-col Recorder • ROS Publish (Nav/Goal/E-Stop) • Config TOML
```

### Kebijakan Memori & Backpressure
- **Zero-Disk Streaming:** File `.bag` 10 GB dibaca per chunk terindeks (~1–4 MB di RAM pada satu waktu); memori tidak pernah tumbuh terhadap durasi perjalanan.
- **Drop-Oldest Policy:** Jika GPU/AI sempat melambat atau UI tertinggal, frame persepsi lama otomatis diganti oleh frame terbaru di `watch` channel.
- **Fixed Ring Buffers:** Grafik telemetri di halaman **Data** dibatasi 600 sampel per kanal (~60 detik @ 10 Hz); log runtime dibatasi 300 baris.
