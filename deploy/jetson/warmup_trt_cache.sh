#!/usr/bin/env bash
# Prepare Jetson Xavier NX power mode (20W 6-core) & TensorRT FP16 engine cache directory
set -euo pipefail

CACHE_DIR="${VEPTRON_TRT_CACHE_DIR:-$HOME/.cache/veptron/trt}"
MODELS_DIR="${1:-./models}"

echo "[VEPTRON] Preparing TensorRT FP16 engine cache at: ${CACHE_DIR}"
mkdir -p "${CACHE_DIR}"

if command -v nvpmodel >/dev/null 2>&1; then
  echo "[VEPTRON] Current Jetson nvpmodel:"
  nvpmodel -q || true
  echo "[TIP] For stable 10 Hz perception + 60 FPS UI, lock 20W 6-core mode:"
  echo "      sudo nvpmodel -m 8 && sudo jetson_clocks"
fi

echo "[VEPTRON] Verifying ONNX models in ${MODELS_DIR}:"
for req in "yolo11s-seg.onnx" "centerpoint_base/pts_backbone_neck_head.onnx"; do
  if [[ -f "${MODELS_DIR}/${req}" ]]; then
    echo "  [OK] ${MODELS_DIR}/${req}"
  else
    echo "  [MISSING] ${MODELS_DIR}/${req} (engine will gracefully fall back to geometric-only)"
  fi
done

echo "[VEPTRON] First launch with --features jetson-trt builds FP16 TensorRT plans into ${CACHE_DIR} (~2-4 min once)."
echo "[VEPTRON] Subsequent launches load cached engines in < 3 seconds."
