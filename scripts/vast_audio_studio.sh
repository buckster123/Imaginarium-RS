#!/usr/bin/env bash
# Headless 3-Engine Open-Weight Audio Studio bootstrap for CUDA GPUs (80-96 GB single GPU or 2x96 GB).
#
# Launches three isolated `uv` virtualenvs on loopback ports (tunnel via SSH `-L 8814..8816`):
#   :8814  MiniMax-Music3        [CustomRestricted] (SGLang-Omni, BF16 8B AR + FP32 DiT/DAV, 32 kHz stereo)
#   :8815  ACE-Step 1.5 XL       [Apache-2.0]       (acestep-v15-xl-turbo 4B DiT + 4B LM, 48 kHz stereo)
#   :8816  Stable Audio 3.0      [CustomRestricted] (sa3_server.py + Flash Attention 2, medium + small-sfx, 44.1 kHz stereo)
#
# Usage (on a CUDA 12.8 Ubuntu 22.04/24.04 Vast.ai host, e.g. A100 80GB / RTX PRO 6000 96GB):
#   HF_TOKEN=hf_... bash vast_audio_studio.sh install
#   bash vast_audio_studio.sh start
#   bash vast_audio_studio.sh status
#   bash vast_audio_studio.sh stop
#
# Environment overrides:
#   HF_HOME=/data/hf_cache                Shared Hugging Face cache dir
#   MUSIC3_MODEL_DIR=/data/models/MiniMax-Music3
#   MUSIC3_MEM_FRACTION=0.35              SGLang AR static VRAM share (0.35 fits all 3 models on 80 GB)
#   ACESTEP_DIT=acestep-v15-xl-turbo      or acestep-v15-xl-sft
#   ACESTEP_LM=acestep-5Hz-lm-4B          or acestep-5Hz-lm-1.7B
#   SA3_PRELOAD=medium,small-sfx          Models preloaded on :8816
#   SA3_SERVER_PY=/root/sa3_server.py     Path to Imaginarium-RS/scripts/sa3_server.py

set -euo pipefail

export PATH="/root/.local/bin:/usr/local/cuda/bin:${PATH}"
export HF_HOME="${HF_HOME:-/data/hf_cache}"
MUSIC3_MODEL_DIR="${MUSIC3_MODEL_DIR:-/data/models/MiniMax-Music3}"
MUSIC3_MEM_FRACTION="${MUSIC3_MEM_FRACTION:-0.35}"
ACESTEP_DIT="${ACESTEP_DIT:-acestep-v15-xl-turbo}"
ACESTEP_LM="${ACESTEP_LM:-acestep-5Hz-lm-4B}"
SA3_PRELOAD="${SA3_PRELOAD:-medium,small-sfx}"
SA3_SERVER_PY="${SA3_SERVER_PY:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/sa3_server.py}"

sync_hf_token() {
  mkdir -p "${HF_HOME}" /root/.cache/huggingface
  if [[ -n "${HF_TOKEN:-}" ]]; then
    printf '%s' "${HF_TOKEN}" > "${HF_HOME}/token"
    chmod 600 "${HF_HOME}/token"
  elif [[ -f /root/.cache/huggingface/token && ! -f "${HF_HOME}/token" ]]; then
    cp /root/.cache/huggingface/token "${HF_HOME}/token"
    chmod 600 "${HF_HOME}/token"
  fi
}

cmd_install() {
  sync_hf_token
  mkdir -p /opt/venvs /data/models

  echo "[audio-studio] Installing OS prerequisites (python3.12-dev required by cdifflib/sglang-omni)..."
  apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq \
    git curl ffmpeg libsndfile1 sox build-essential pkg-config ninja-build python3.12-dev

  if ! command -v uv >/dev/null 2>&1; then
    curl -LsSf https://astral.sh/uv/install.sh | sh
  fi

  echo "[audio-studio] 1/3 Installing SGLang-Omni (MiniMax-Music3) into /opt/venvs/music3..."
  if [[ ! -d /opt/sglang-omni ]]; then
    git clone --depth 1 https://github.com/sgl-project/sglang-omni.git /opt/sglang-omni
  fi
  uv venv /opt/venvs/music3 --python 3.12
  (
    cd /opt/sglang-omni
    uv pip install --python /opt/venvs/music3/bin/python --prerelease=allow -e .
    # Stale flashinfer-cubin breaks flashinfer-python==0.6.17
    uv pip uninstall --python /opt/venvs/music3/bin/python -y flashinfer-cubin || true
    uv pip install --python /opt/venvs/music3/bin/python "huggingface_hub[hf_xet]"
  )
  /opt/venvs/music3/bin/hf download MiniMaxAI/MiniMax-Music3 --local-dir "${MUSIC3_MODEL_DIR}"

  echo "[audio-studio] 2/3 Installing ACE-Step 1.5 XL into /opt/ACE-Step-1.5/.venv..."
  if [[ ! -d /opt/ACE-Step-1.5 ]]; then
    git clone --depth 1 https://github.com/ACE-Step/ACE-Step-1.5.git /opt/ACE-Step-1.5
  fi
  (
    cd /opt/ACE-Step-1.5
    uv sync
  )

  echo "[audio-studio] 3/3 Installing Stable Audio 3.0 + Flash Attention 2 into /opt/venvs/sa3..."
  if [[ ! -d /opt/stable-audio-3 ]]; then
    git clone --depth 1 https://github.com/Stability-AI/stable-audio-3.git /opt/stable-audio-3
  fi
  uv venv /opt/venvs/sa3 --python 3.12
  uv pip install --python /opt/venvs/sa3/bin/python \
    torch==2.7.1 torchaudio==2.7.1 --index-url https://download.pytorch.org/whl/cu128
  uv pip install --python /opt/venvs/sa3/bin/python \
    -e /opt/stable-audio-3 fastapi uvicorn soundfile python-multipart packaging wheel ninja setuptools

  local abi
  abi="$(/opt/venvs/sa3/bin/python -c 'import torch; print("TRUE" if torch._C._GLIBCXX_USE_CXX11_ABI else "FALSE")')"
  echo "[audio-studio] Installing prebuilt flash-attn wheel (CXX11_ABI=${abi})..."
  uv pip install --python /opt/venvs/sa3/bin/python \
    "https://github.com/Dao-AILab/flash-attention/releases/download/v2.8.3/flash_attn-2.8.3+cu12torch2.7cxx11abi${abi}-cp312-cp312-linux_x86_64.whl" \
    || MAX_JOBS=32 uv pip install --python /opt/venvs/sa3/bin/python --no-build-isolation flash-attn

  /opt/venvs/sa3/bin/python -c 'import torch, stable_audio_3; from flash_attn import flash_attn_func; print("SA3_READY", torch.__version__, torch.cuda.is_available())'
  echo "[audio-studio] Install complete!"
}

cmd_start() {
  sync_hf_token
  echo "[audio-studio] LICENSE NOTICE: MiniMax-Music3 (:8814) & Stable Audio 3.0 (:8816) carry CustomRestricted weights; ACE-Step 1.5 XL (:8815) is Apache-2.0 commercial-safe."

  if [[ ! -f "${SA3_SERVER_PY}" ]]; then
    echo "[audio-studio] ERROR: sa3_server.py not found at ${SA3_SERVER_PY}" >&2
    exit 1
  fi

  echo "[audio-studio] Starting Stable Audio 3.0 (:8816, preload=${SA3_PRELOAD})..."
  nohup /opt/venvs/sa3/bin/python "${SA3_SERVER_PY}" \
    --host 127.0.0.1 --port 8816 --preload "${SA3_PRELOAD}" \
    > /tmp/sa3.log 2>&1 < /dev/null &

  echo "[audio-studio] Starting ACE-Step 1.5 XL (:8815, dit=${ACESTEP_DIT}, lm=${ACESTEP_LM})..."
  (
    cd /opt/ACE-Step-1.5
    ACESTEP_CONFIG_PATH="${ACESTEP_DIT}" \
    ACESTEP_LM_MODEL_PATH="${ACESTEP_LM}" \
    ACESTEP_LM_BACKEND="pt" \
    ACESTEP_INIT_LLM="true" \
    ACESTEP_NO_INIT="false" \
    ACESTEP_OFFLOAD_TO_CPU="false" \
    nohup .venv/bin/acestep-api \
      --host 127.0.0.1 --port 8815 \
      --init-llm --lm-model-path "${ACESTEP_LM}" \
      --download-source huggingface \
      > /tmp/acestep.log 2>&1 < /dev/null &
  )

  local gpu_count
  gpu_count="$(nvidia-smi --query-gpu=index --format=csv,noheader 2>/dev/null | wc -l | tr -d ' ')"
  local music3_devs="${MUSIC3_CUDA_VISIBLE_DEVICES:-0}"
  local music3_steps="${MUSIC3_DIT_STEPS:-30}"
  if [[ -z "${MUSIC3_CUDA_VISIBLE_DEVICES:-}" && "${gpu_count:-1}" -ge 2 ]]; then
    music3_devs="0,1"
    music3_steps="${MUSIC3_DIT_STEPS:-45}"
  fi
  echo "[audio-studio] Starting MiniMax-Music3 (:8814, gpus=${music3_devs}, dit_steps=${music3_steps}, mem_fraction_static=${MUSIC3_MEM_FRACTION})..."
  CUDA_VISIBLE_DEVICES="${music3_devs}" \
  nohup /opt/venvs/music3/bin/sgl-omni serve \
    --model-path "${MUSIC3_MODEL_DIR}" \
    --model-name MiniMaxAI/MiniMax-Music3 \
    --host 127.0.0.1 --port 8814 \
    --dit_dav.factory.dit_steps "${music3_steps}" \
    --minimax_music3_ar.engine.mem_fraction_static "${MUSIC3_MEM_FRACTION}" \
    > /tmp/music3.log 2>&1 < /dev/null &

  echo "[audio-studio] All three daemons launched. Logs: /tmp/{music3,acestep,sa3}.log"
}

cmd_status() {
  echo "=== GPU VRAM ==="
  nvidia-smi --query-gpu=name,memory.used,memory.total,utilization.gpu --format=csv,noheader || true
  echo "=== :8814 MiniMax-Music3 ==="
  curl -sS --max-time 3 http://127.0.0.1:8814/health || echo "NOT_READY"
  echo ""
  echo "=== :8815 ACE-Step 1.5 XL ==="
  curl -sS --max-time 3 http://127.0.0.1:8815/health || echo "NOT_READY"
  echo ""
  echo "=== :8816 Stable Audio 3.0 ==="
  curl -sS --max-time 3 http://127.0.0.1:8816/health || echo "NOT_READY"
  echo ""
}

cmd_stop() {
  pkill -f "sgl-omni serve" || true
  pkill -f "acestep-api" || true
  pkill -f "sa3_server.py" || true
  echo "[audio-studio] Stopped all audio studio servers."
}

case "${1:-}" in
  install) cmd_install ;;
  start)   cmd_start ;;
  status)  cmd_status ;;
  stop)    cmd_stop ;;
  *)
    echo "Usage: $0 {install|start|status|stop}" >&2
    exit 2
    ;;
esac
