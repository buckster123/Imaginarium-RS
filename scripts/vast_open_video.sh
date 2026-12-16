#!/usr/bin/env bash
# Turnkey Vast.ai / local GPU launcher for Imaginarium-RS Artist-Safe Open Video Stack
# Serves Apache-2.0 Wan2.2 / Wan2.1-VACE & Indie-Safe Lightricks LTX-2.5 over vLLM-Omni (:8813)
#
# Usage:
#   ./scripts/vast_open_video.sh <recipe> [start|download|status|stop]
#
# Recipes (verified for single 96 GB RTX PRO 6000 Blackwell or 48–80 GB GPUs):
#   wan22-ti2v-5b      Apache-2.0 Wan-AI/Wan2.2-TI2V-5B-Diffusers (~21 GiB loaded / ~30 GiB peak BF16)
#   wan22-t2v-a14b     Apache-2.0 Wan-AI/Wan2.2-T2V-A14B-Diffusers (MoE 28B/14B active)
#   wan22-i2v-a14b     Apache-2.0 Wan-AI/Wan2.2-I2V-A14B-Diffusers (MoE 28B/14B active)
#   wan-vace-14b       Apache-2.0 Wan-AI/Wan2.1-VACE-14B-diffusers (Visual Forge 5-Pass Bridge!)
#   ltx25-1stage       Indie-Safe (<$10M/yr) Lightricks/LTX-2.5-Diffusers (960x544, 8 steps, 48kHz A/V)
#   ltx25-2stage       Indie-Safe (<$10M/yr) Lightricks/LTX-2.5-Diffusers (1920x1088, 8+3 steps, 48kHz A/V)
#
# Notes:
# - LTX-2.5 is gated on Hugging Face: export HF_TOKEN=hf_... before running.
# - LTX-2.5 download automatically passes --exclude "transformer_full/*" (~72 GB instead of 110 GB!).
# - Pair with SSH port-forward: ssh -N -L 8813:127.0.0.1:8813 root@<vast-host> -p <port>
# - Then run: imaginarium video gen --model wan-vace-14b --control-type edges --control-ref library:<id> ...

set -euo pipefail

RECIPE="${1:-wan22-ti2v-5b}"
ACTION="${2:-start}"
PORT="${IMAGINARIUM_VLLM_OMNI_PORT:-8813}"
MODEL_ROOT="${MODEL_ROOT:-/data/models}"
PID_FILE="/tmp/vllm_open_video.pid"
LOG_FILE="/tmp/vllm_open_video.log"

case "$RECIPE" in
  wan22-ti2v-5b)
    REPO="Wan-AI/Wan2.2-TI2V-5B-Diffusers"
    LOCAL_DIR="$MODEL_ROOT/Wan2.2-TI2V-5B-Diffusers"
    EXTRA_FLAGS="--vae-use-tiling"
    DOWNLOAD_EXCLUDES=""
    ;;
  wan22-t2v-a14b)
    REPO="Wan-AI/Wan2.2-T2V-A14B-Diffusers"
    LOCAL_DIR="$MODEL_ROOT/Wan2.2-T2V-A14B-Diffusers"
    EXTRA_FLAGS="--vae-use-tiling"
    DOWNLOAD_EXCLUDES=""
    ;;
  wan22-i2v-a14b)
    REPO="Wan-AI/Wan2.2-I2V-A14B-Diffusers"
    LOCAL_DIR="$MODEL_ROOT/Wan2.2-I2V-A14B-Diffusers"
    EXTRA_FLAGS="--vae-use-tiling"
    DOWNLOAD_EXCLUDES=""
    ;;
  wan-vace-14b)
    REPO="Wan-AI/Wan2.1-VACE-14B-diffusers"
    LOCAL_DIR="$MODEL_ROOT/Wan2.1-VACE-14B-diffusers"
    EXTRA_FLAGS="--vae-use-tiling"
    DOWNLOAD_EXCLUDES=""
    ;;
  ltx25-1stage)
    REPO="Lightricks/LTX-2.5-Diffusers"
    LOCAL_DIR="$MODEL_ROOT/LTX-2.5-Diffusers"
    EXTRA_FLAGS="--model-class-name LTX2DistilledOneStagePipeline"
    DOWNLOAD_EXCLUDES="transformer_full/*"
    ;;
  ltx25-2stage)
    REPO="Lightricks/LTX-2.5-Diffusers"
    LOCAL_DIR="$MODEL_ROOT/LTX-2.5-Diffusers"
    EXTRA_FLAGS="--model-class-name LTX2DistilledTwoStagePipeline"
    DOWNLOAD_EXCLUDES="transformer_full/*"
    ;;
  *)
    echo "Unknown recipe: $RECIPE" >&2
    echo "Valid recipes: wan22-ti2v-5b | wan22-t2v-a14b | wan22-i2v-a14b | wan-vace-14b | ltx25-1stage | ltx25-2stage" >&2
    exit 1
    ;;
esac

download_weights() {
  mkdir -p "$LOCAL_DIR"
  echo "[open-video] Downloading $REPO -> $LOCAL_DIR ..."
  if [[ -n "$DOWNLOAD_EXCLUDES" ]]; then
    hf download "$REPO" --local-dir "$LOCAL_DIR" --exclude "$DOWNLOAD_EXCLUDES"
  else
    hf download "$REPO" --local-dir "$LOCAL_DIR"
  fi
}

case "$ACTION" in
  download)
    download_weights
    ;;
  start)
    if [[ ! -d "$LOCAL_DIR" || -z "$(ls -A "$LOCAL_DIR" 2>/dev/null)" ]]; then
      download_weights
    fi
    echo "[open-video] Starting vLLM-Omni ($RECIPE -> $REPO) on 127.0.0.1:$PORT ..."
    nohup vllm serve "$LOCAL_DIR" \
      --served-model-name "$REPO" \
      --omni \
      --host 127.0.0.1 \
      --port "$PORT" \
      $EXTRA_FLAGS \
      >"$LOG_FILE" 2>&1 &
    echo $! >"$PID_FILE"
    echo "[open-video] PID=$(cat "$PID_FILE") | log=$LOG_FILE"
    echo "[open-video] Waiting for http://127.0.0.1:$PORT/v1/models ..."
    for _ in $(seq 1 90); do
      if curl -sf "http://127.0.0.1:$PORT/v1/models" >/dev/null 2>&1; then
        echo "[open-video] READY: $(curl -s "http://127.0.0.1:$PORT/v1/models")"
        exit 0
      fi
      sleep 2
    done
    echo "[open-video] Still booting — inspect $LOG_FILE"
    ;;
  status)
    if curl -sf "http://127.0.0.1:$PORT/v1/models"; then
      echo ""
    else
      echo "[open-video] Not reachable on 127.0.0.1:$PORT"
      exit 1
    fi
    ;;
  stop)
    if [[ -f "$PID_FILE" ]]; then
      kill "$(cat "$PID_FILE")" 2>/dev/null || true
      rm -f "$PID_FILE"
      echo "[open-video] Stopped."
    else
      echo "[open-video] No PID file found."
    fi
    ;;
  *)
    echo "Unknown action: $ACTION (expected start|download|status|stop)" >&2
    exit 1
    ;;
esac
