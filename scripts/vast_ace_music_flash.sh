#!/usr/bin/env bash
# One-shot Vast.ai / Linux GPU bootstrapper for ACE Music v1 Flash (:23765).
# Verified on 1x RTX 4090 24 GB (BF16 vLLM + PyTorch DiT + ear-VAE2 48 kHz lossless WAV/FLAC, ~48s/track).
# License: ACE Music v1 Flash Community License (https://acemusic.ai).
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
# gcc/g++ are required by Triton kernel compilation on bare nvidia/cuda:runtime images!
apt-get install -y -qq curl git ffmpeg ca-certificates zstd gcc g++ >/dev/null

if ! command -v acemusic >/dev/null 2>&1 && [ ! -x "$HOME/.local/bin/acemusic" ]; then
  curl -fsSL https://github.com/ACE-Music/ACE-Music-V1-Flash/releases/latest/download/install.sh | sh
fi
export PATH="$HOME/.local/bin:$PATH"

acemusic hardware || true
acemusic service stop 2>/dev/null || true
sleep 1
acemusic service start

curl -sS --max-time 5 http://127.0.0.1:23765/api/info
echo ""
echo "ACE_MUSIC_V1_FLASH_READY at http://127.0.0.1:23765 (tunnel via: ssh -N -L 127.0.0.1:23765:127.0.0.1:23765 ...)"
