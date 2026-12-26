#!/usr/bin/env bash
# Turnkey Multi-Model Vast.ai / Local GPU Launcher for Imaginarium-RS Open Video Stack
# Serves Apache-2.0 Wan2.2 / Wan2.1-VACE & Indie-Safe Lightricks LTX-2.5 over vLLM-Omni (:8813),
# with single-rig multi-model `prefetch` + fast VRAM `switch` hot-swap (zero re-download!).
#
# Usage:
#   ./scripts/vast_open_video.sh start <recipe>                      # start vLLM-Omni (:8813) for <recipe>
#   ./scripts/vast_open_video.sh download <recipe>                   # download weights only
#   ./scripts/vast_open_video.sh <recipe> [start|download|status|stop]
#   ./scripts/vast_open_video.sh prefetch <recipe1> [recipe2 ...]   # pre-stage multiple models on one big disk
#   ./scripts/vast_open_video.sh switch <recipe>                     # hot-swap active :8813 model (~20s, zero re-download)
#   ./scripts/vast_open_video.sh list                                # list cached local models + active :8813 model
#
# Recipes (single 96 GB RTX PRO 6000 Blackwell or 48–80 GB GPUs):
#   wan22-ti2v-5b      [Apache-2.0]      Wan-AI/Wan2.2-TI2V-5B-Diffusers (~21 GiB loaded / ~30 GiB peak BF16)
#   wan22-t2v-a14b     [Apache-2.0]      Wan-AI/Wan2.2-T2V-A14B-Diffusers (MoE 28B/14B active)
#   wan22-i2v-a14b     [Apache-2.0]      Wan-AI/Wan2.2-I2V-A14B-Diffusers (MoE 28B/14B active)
#   wan-vace-14b       [Apache-2.0]      Wan-AI/Wan2.1-VACE-14B-diffusers (Visual Forge 5-Pass Bridge!)
#   ltx25-1stage       [Indie-Safe]      Lightricks/LTX-2.5-Diffusers (960x544, 8 steps, 48kHz A/V; ~72 GB disk)
#   ltx25-2stage       [Indie-Safe]      Lightricks/LTX-2.5-Diffusers (1920x1088, 8+3 steps, 48kHz A/V; ~72 GB disk)
#   h3-regen-2k        [CustomRestricted] Efficient-Large-Model/Open-H3-Regenerate-2K (REQUIRES 2x H200 141 GB SP2!)
#
# Multi-Model Single-Rig Playbook:
#   1. Rent ONE Vast.ai rig with a large NVMe disk (350–500 GB) so multiple weights + output batches fit comfortably.
#   2. ./scripts/vast_open_video.sh prefetch wan22-ti2v-5b wan-vace-14b ltx25-1stage
#   3. ./scripts/vast_open_video.sh start wan-vace-14b
#   4. SSH tunnel: ssh -N -L 8813:127.0.0.1:8813 root@<vast-host> -p <port>
#   5. Hot-swap mid-session without restarting `imaginarium serve` (2s TTL auto-discovery!):
#      ./scripts/vast_open_video.sh switch ltx25-1stage
#
# Notes:
# - LTX-2.5 is gated on Hugging Face: export HF_TOKEN=hf_... before downloading.
# - LTX-2.5 download automatically passes --exclude "transformer_full/*" (~72 GB instead of 110 GB!).

set -euo pipefail

PORT="${IMAGINARIUM_VLLM_OMNI_PORT:-8813}"
MODEL_ROOT="${MODEL_ROOT:-/data/models}"
PID_FILE="/tmp/vllm_open_video.pid"
LOG_FILE="/tmp/vllm_open_video.log"
ACTIVE_FILE="/tmp/vllm_open_video.active"

resolve_recipe() {
  local recipe="$1"
  EXTRA_FLAGS="--vae-use-tiling"
  DOWNLOAD_EXCLUDES=""
  LICENSE_NOTE="Apache-2.0"
  case "$recipe" in
    wan22-ti2v-5b)
      REPO="Wan-AI/Wan2.2-TI2V-5B-Diffusers"
      LOCAL_DIR="$MODEL_ROOT/Wan2.2-TI2V-5B-Diffusers"
      ;;
    wan22-t2v-a14b)
      REPO="Wan-AI/Wan2.2-T2V-A14B-Diffusers"
      LOCAL_DIR="$MODEL_ROOT/Wan2.2-T2V-A14B-Diffusers"
      ;;
    wan22-i2v-a14b)
      REPO="Wan-AI/Wan2.2-I2V-A14B-Diffusers"
      LOCAL_DIR="$MODEL_ROOT/Wan2.2-I2V-A14B-Diffusers"
      ;;
    wan-vace-14b)
      REPO="Wan-AI/Wan2.1-VACE-14B-diffusers"
      LOCAL_DIR="$MODEL_ROOT/Wan2.1-VACE-14B-diffusers"
      ;;
    ltx25-1stage)
      REPO="Lightricks/LTX-2.5-Diffusers"
      LOCAL_DIR="$MODEL_ROOT/LTX-2.5-Diffusers"
      EXTRA_FLAGS="--model-class-name LTX2DistilledOneStagePipeline"
      DOWNLOAD_EXCLUDES="transformer_full/*"
      LICENSE_NOTE="Indie-Safe (<\$10M/yr)"
      ;;
    ltx25-2stage)
      REPO="Lightricks/LTX-2.5-Diffusers"
      LOCAL_DIR="$MODEL_ROOT/LTX-2.5-Diffusers"
      EXTRA_FLAGS="--model-class-name LTX2DistilledTwoStagePipeline"
      DOWNLOAD_EXCLUDES="transformer_full/*"
      LICENSE_NOTE="Indie-Safe (<\$10M/yr)"
      ;;
    h3-regen-2k)
      REPO="Efficient-Large-Model/Open-H3-Regenerate-2K"
      LOCAL_DIR="$MODEL_ROOT/Open-H3-Regenerate-2K"
      EXTRA_FLAGS="--tensor-parallel-size 2 --ulysses-degree 2"
      LICENSE_NOTE="CustomRestricted (2x H200 141 GB SP2 required; mixed upstream adapter licenses)"
      ;;
    *)
      echo "Unknown recipe: $recipe" >&2
      echo "Valid recipes: wan22-ti2v-5b | wan22-t2v-a14b | wan22-i2v-a14b | wan-vace-14b | ltx25-1stage | ltx25-2stage | h3-regen-2k" >&2
      exit 1
      ;;
  esac
}

download_weights() {
  local recipe="$1"
  resolve_recipe "$recipe"
  mkdir -p "$LOCAL_DIR"
  echo "[open-video] Downloading [$LICENSE_NOTE] $REPO -> $LOCAL_DIR ..."
  if [[ -n "$DOWNLOAD_EXCLUDES" ]]; then
    hf download "$REPO" --local-dir "$LOCAL_DIR" --exclude "$DOWNLOAD_EXCLUDES"
  else
    hf download "$REPO" --local-dir "$LOCAL_DIR"
  fi
}

stop_server() {
  if [[ -f "$PID_FILE" ]]; then
    local pid
    pid="$(cat "$PID_FILE")"
    if kill -0 "$pid" 2>/dev/null; then
      echo "[open-video] Stopping active vLLM-Omni (PID=$pid)..."
      kill "$pid" 2>/dev/null || true
      for _ in $(seq 1 30); do
        if ! kill -0 "$pid" 2>/dev/null; then
          break
        fi
        sleep 1
      done
      if kill -0 "$pid" 2>/dev/null; then
        kill -9 "$pid" 2>/dev/null || true
      fi
    fi
    rm -f "$PID_FILE" "$ACTIVE_FILE"
    # Give CUDA driver a beat to release VRAM cleanly before next model boot
    sleep 2
    echo "[open-video] Stopped."
  else
    echo "[open-video] No PID file found."
  fi
}

start_server() {
  local recipe="$1"
  resolve_recipe "$recipe"
  if [[ "$recipe" == "h3-regen-2k" ]]; then
    echo "[open-video] WARNING: $recipe is CustomRestricted and requires 2x H200 (141 GB each, SP2)."
  fi
  if [[ ! -d "$LOCAL_DIR" || -z "$(ls -A "$LOCAL_DIR" 2>/dev/null)" ]]; then
    download_weights "$recipe"
  fi
  if [[ -f "$PID_FILE" ]] && kill -0 "$(cat "$PID_FILE")" 2>/dev/null; then
    echo "[open-video] Existing server running — stopping cleanly before starting $recipe..."
    stop_server
  fi
  echo "[open-video] Starting vLLM-Omni ($recipe [$LICENSE_NOTE] -> $REPO) on 127.0.0.1:$PORT ..."
  # shellcheck disable=SC2086
  nohup vllm serve "$LOCAL_DIR" \
    --served-model-name "$REPO" \
    --omni \
    --host 127.0.0.1 \
    --port "$PORT" \
    $EXTRA_FLAGS \
    >"$LOG_FILE" 2>&1 &
  echo $! >"$PID_FILE"
  echo "$recipe ($REPO)" >"$ACTIVE_FILE"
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
}

CMD="${1:-}"
case "$CMD" in
  prefetch)
    shift
    if [[ $# -eq 0 ]]; then
      echo "Usage: $0 prefetch <recipe1> [recipe2 ...]" >&2
      exit 1
    fi
    for r in "$@"; do
      download_weights "$r"
    done
    echo "[open-video] Prefetch complete. Cached models under $MODEL_ROOT:"
    du -sh "$MODEL_ROOT"/* 2>/dev/null || true
    ;;
  switch)
    TARGET="${2:-}"
    if [[ -z "$TARGET" ]]; then
      echo "Usage: $0 switch <recipe>" >&2
      exit 1
    fi
    stop_server
    start_server "$TARGET"
    ;;
  list)
    echo "[open-video] Cached models in $MODEL_ROOT:"
    if [[ -d "$MODEL_ROOT" ]]; then
      du -sh "$MODEL_ROOT"/* 2>/dev/null || echo "  (none yet)"
    else
      echo "  (directory not created yet)"
    fi
    echo "[open-video] Active on 127.0.0.1:$PORT:"
    if curl -sf "http://127.0.0.1:$PORT/v1/models"; then
      echo ""
    else
      echo "  (not running)"
    fi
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
    stop_server
    ;;
  start)
    start_server "${2:-wan22-ti2v-5b}"
    ;;
  download)
    download_weights "${2:-wan22-ti2v-5b}"
    ;;
  *)
    RECIPE="${1:-wan22-ti2v-5b}"
    ACTION="${2:-start}"
    case "$ACTION" in
      download) download_weights "$RECIPE" ;;
      start)    start_server "$RECIPE" ;;
      status)
        if curl -sf "http://127.0.0.1:$PORT/v1/models"; then
          echo ""
        else
          echo "[open-video] Not reachable on 127.0.0.1:$PORT"
          exit 1
        fi
        ;;
      stop)     stop_server ;;
      *)
        echo "Unknown action: $ACTION (expected start|download|status|stop, or top-level prefetch|switch|list)" >&2
        exit 1
        ;;
    esac
    ;;
esac
