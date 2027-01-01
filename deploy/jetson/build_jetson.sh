#!/usr/bin/env bash
# Native release build & bundle script for NVIDIA Jetson Xavier NX (aarch64, JetPack 5.1.x / L4T R35.x)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist/jetson-aarch64"

echo "[VEPTRON] Target check: $(uname -m) · $(uname -s)"
if [[ "$(uname -m)" != "aarch64" ]]; then
  echo "[WARN] Not running on aarch64 Jetson host; proceeding with host release build."
fi

echo "[VEPTRON] Checking Vulkan driver availability..."
if command -v vulkaninfo >/dev/null 2>&1; then
  vulkaninfo --summary 2>/dev/null | grep -E "deviceName|apiVersion" || true
else
  echo "[WARN] vulkaninfo not installed (install with: sudo apt-get install -y vulkan-tools)"
fi

echo "[VEPTRON] Building release binary (wgpu Vulkan + TensorRT FP16 EP)..."
cd "${ROOT_DIR}"
cargo build --release -p veptron-app --features jetson-trt

echo "[VEPTRON] Staging deployment bundle into ${DIST_DIR}..."
rm -rf "${DIST_DIR}"
mkdir -p "${DIST_DIR}/assets/models" "${DIST_DIR}/config" "${DIST_DIR}/models" "${DIST_DIR}/logs" "${DIST_DIR}/recordings"

cp "${ROOT_DIR}/target/release/veptron" "${DIST_DIR}/veptron"
cp "${ROOT_DIR}/assets/models/mevi3d.glb" "${DIST_DIR}/assets/models/mevi3d.glb"
cp "${ROOT_DIR}/config/rig_extrinsics.json" "${DIST_DIR}/config/rig_extrinsics.json"
cp "${ROOT_DIR}/deploy/jetson/warmup_trt_cache.sh" "${DIST_DIR}/warmup_trt_cache.sh"
chmod +x "${DIST_DIR}/veptron" "${DIST_DIR}/warmup_trt_cache.sh"

echo "[VEPTRON] Bundle ready:"
ls -lh "${DIST_DIR}/veptron" "${DIST_DIR}/assets/models/mevi3d.glb"
echo "[NEXT] Copy ONNX models (yolo11s-seg.onnx, centerpoint_base/) into ${DIST_DIR}/models/ and run ./warmup_trt_cache.sh"
