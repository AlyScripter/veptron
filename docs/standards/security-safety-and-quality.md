# Standar Keamanan (Security), Keselamatan (Safety) & Kualitas Kode

---

## 1. Keamanan Memori & Zero-Panic Discipline

1. **Workspace Lints Wajib (`Cargo.toml`):**
   ```toml
   [workspace.lints.rust]
   unsafe_code = "forbid"
   missing_debug_implementations = "warn"

   [workspace.lints.clippy]
   all = { level = "warn", priority = -1 }
   pedantic = { level = "warn", priority = -1 }
   unwrap_used = "deny"
   expect_used = "deny"
   panic = "deny"
   dbg_macro = "deny"
   todo = "deny"
   ```
2. **Graceful Degradation:** Kegagalan memuat model ONNX, kehilangan koneksi ROS, berkas `.bag` korup, atau ketiadaan internet/API key **tidak boleh** memicu panic; tampilkan pesan status tenang dan fallback ke mode aman.

---

## 2. Keamanan Jaringan, File & Proses

1. **Zero Command Injection:** Dilarang memanggil shell (`powershell -Command`, `cmd /C`, `bash -c`, `sh -c`). Karena streaming rosbag dan persepsi kini berjalan **native in-process di Rust**, tidak ada lagi kebutuhan spawn `docker exec`, `taskkill`, atau `python fase10_stream.py`!
2. **Validasi Berkas `.bag` & Input Jaringan:**
   - Validasi header `#ROSBAG V2.0\n`, batas ukuran chunk terdekompresi LZ4 (maks `64 MB` per chunk untuk mencegah *decompression bomb* OOM), dan validasi panjang buffer sebelum slice indexing.
   - WebSocket `rosbridge`: batas frame maks `2 MB`, validasi skema `ws://` / `wss://`.
   - MJPEG stream: batas frame JPEG maks `2 MB`, read timeout `5 detik`, validasi skema `http://` / `https://`.
   - Semua koordinat float (`x, y, z, yaw, lat, lon, speed`) wajib lolos `.is_finite()` sebelum masuk ke GPU, tracker, atau kontroler.
3. **Secrets Hygiene & Offline-First:**
   - Dilarang membundel `.env` atau API key ke binary/aset.
   - Aplikasi wajib beroperasi 100% offline (peta GeoJSON BRIN + cache tile lokal).
   - Redact semua query param token/key sebelum dicatat oleh `tracing`.

---

## 3. Keselamatan Operasional Kendaraan (Automotive Safety HMI)

1. **Stale-Data Watchdog (`3.0 detik`):**
   - Setiap kanal kritis (`rosbridge`, LiDAR, Kamera, GPS, Speed) mencatat `Instant` pembaruan terakhir.
   - Jika idle/putus > `3.0 detik` (saat mode Live atau saat Rosbag tidak di-pause), bersihkan point cloud & bounding box basi dan tampilkan status **STALE / DISCONNECTED**.
2. **Emergency Stop (`/cbf/emergency_stop`) & Control Interlocks:**
   - Tombol E-Stop 1-klik kontras tinggi tanpa dialog modal, mengirim latch `true` hingga dilepas secara eksplisit dengan konfirmasi.
   - Pembatalan navigasi saat status `Navigating` memerlukan dialog konfirmasi dan langsung mempublikasikan perintah `STOP`.
3. **Audit Trail & Log Terbatas:**
   - Catat seluruh perintah kontrol keluar via `tracing::info!` ke rolling log berbatas ukuran (maks `5 × 10 MB`) agar penyimpanan Jetson tidak penuh.

---

## 4. Strategi Pengujian Wajib

1. **Contract & Math Tests (`veptron-core`):** Transformasi SE(2), GPS→ego waypoint projection, kinematic path predictor, validasi payload ROS (`NaN`/oversized), CSV 19 kolom, dan safety state machine.
2. **Streaming Bag Tests (`veptron-bag`):** Pembacaan header/index/LZ4 chunk, seek, loop, dan proteksi chunk korup tanpa menulis file ke disk.
3. **Causal Perception Tests (`veptron-perception`):** Approx-Time Synchronizer, `LevelTransform`, `CausalTracker3D` coasting, dan `FastLidarSegmenter` (0% `NaN`, akurasi ground/road, zero disk writes).
4. **Visual Unslop Checklist:** Setiap dari 5 halaman diverifikasi terhadap checklist `.agents/skills/unslop/SKILL.md` pada Light & Dark mode di resolusi `1280×720` dan `1920×1080`.
