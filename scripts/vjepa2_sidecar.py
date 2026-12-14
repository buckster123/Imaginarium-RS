#!/usr/bin/env python3
"""
Tier 1 V-JEPA 2 GPU Sidecar for Imaginarium-RS (`POST /v1/score`, `GET /health`).

Runs Meta's MIT-licensed `facebook/vjepa2-vitl-fpc64-256` (~650 MB BF16/FP16 weights,
~1.2 GB VRAM) right alongside `FastH3-Omni` on a rented Vast.ai Blackwell/4090 rig
(default port `:8817`). Zero ONNX 3D-RoPE export friction; ~50 ms inference on CUDA.

Metrics returned:
  - `physics_score` (0.0..1.0): Zero-reference spatiotemporal coherence / predictor
    surprise score across uniform (or strided) frame windows.
  - `surprise_raw`: Raw latent prediction/velocity error before normalization.
  - `delta_motion_similarity` (optional, when `reference_video` is uploaded):
    Texture-invariant temporal-delta & self-similarity-matrix alignment (avoids
    raw-embedding domain shift between Blender clay guides and photoreal renders!).
  - `glitch_timestamps_s`: Exact clip timestamps where latent velocity/surprise
    exceeds robust MAD spike thresholds.

Usage on Vast.ai GPU rig:
    pip install --no-deps fastapi uvicorn python-multipart transformers av
    python3 scripts/vjepa2_sidecar.py --host 0.0.0.0 --port 8817
"""

from __future__ import annotations

import argparse
import os
import subprocess
import tempfile
import time
from typing import List, Optional, Tuple

import torch
import torch.nn.functional as F
from fastapi import FastAPI, File, Form, Header, HTTPException, UploadFile
import uvicorn

MODEL_ID = os.environ.get("VJEPA2_MODEL", "facebook/vjepa2-vitl-fpc64-256")
AUTH_TOKEN = os.environ.get("IMAGINARIUM_JEPA_TOKEN", "").strip()
IMG_SIZE = 256

app = FastAPI(title="Imaginarium-RS V-JEPA 2 Tier-1 QA Sidecar")
_STATE = {"model": None, "device": None, "dtype": None}


def load_model():
    if _STATE["model"] is not None:
        return _STATE["model"], _STATE["device"], _STATE["dtype"]
    from transformers import AutoModel

    device = "cuda" if torch.cuda.is_available() else "cpu"
    dtype = torch.bfloat16 if (device == "cuda" and torch.cuda.is_bf16_supported()) else (
        torch.float16 if device == "cuda" else torch.float32
    )
    model = AutoModel.from_pretrained(MODEL_ID, torch_dtype=dtype).to(device).eval()
    _STATE["model"] = model
    _STATE["device"] = device
    _STATE["dtype"] = dtype
    return model, device, dtype


def decode_letterboxed_rgb(path: str, sample_frames: int) -> Tuple[torch.Tensor, float]:
    """Decode `sample_frames` uniformly across the clip, letterboxed cleanly to 256x256."""
    probe = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            path,
        ],
        text=True,
    ).strip()
    dur = max(float(probe or "1.0"), 0.25)
    fps = max(sample_frames / dur, 1.0)
    vf = (
        f"fps={fps:.4f},"
        f"scale={IMG_SIZE}:{IMG_SIZE}:force_original_aspect_ratio=decrease,"
        f"pad={IMG_SIZE}:{IMG_SIZE}:(ow-iw)/2:(oh-ih)/2:black,"
        f"format=rgb24"
    )
    raw = subprocess.check_output(
        [
            "ffmpeg",
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            path,
            "-vf",
            vf,
            "-frames:v",
            str(sample_frames),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ]
    )
    frame_bytes = IMG_SIZE * IMG_SIZE * 3
    n = len(raw) // frame_bytes
    if n < 4:
        raise ValueError(f"decoded only {n} frames from {path}")
    # Ensure even frame count for temporal tubelet size 2
    n = (n // 2) * 2
    buf = torch.frombuffer(bytearray(raw[: n * frame_bytes]), dtype=torch.uint8)
    frames = buf.view(n, IMG_SIZE, IMG_SIZE, 3).permute(0, 3, 1, 2).float() / 255.0
    mean = torch.tensor([0.485, 0.456, 0.406]).view(1, 3, 1, 1)
    std = torch.tensor([0.229, 0.224, 0.225]).view(1, 3, 1, 1)
    frames = (frames - mean) / std
    # V-JEPA 2 HF expects [B, T, C, H, W]
    return frames.unsqueeze(0), dur


@torch.inference_mode()
def encode_tubelets(model, device: str, dtype, video_btchw: torch.Tensor) -> torch.Tensor:
    """Return LayerNorm-ed, spatially mean-pooled tubelet embeddings [T/2, D]."""
    x = video_btchw.to(device=device, dtype=dtype)
    out = model(pixel_values_videos=x)
    hidden = out.last_hidden_state.float()  # [1, (T/2)*16*16, D]
    t_tub = video_btchw.shape[1] // 2
    spatial = hidden.shape[1] // t_tub
    tokens = hidden.view(t_tub, spatial, -1)
    tokens = F.layer_norm(tokens, (tokens.shape[-1],))
    return tokens.mean(dim=1)  # [T/2, D]


@torch.inference_mode()
def score_physics(model, device: str, dtype, video_btchw: torch.Tensor, dur: float):
    """
    Compute zero-reference physics/temporal coherence score:
    1. If predictor head is available, evaluate context->future masked prediction error.
    2. Combine with tubelet-level temporal acceleration/velocity spike detection for
       exact `glitch_timestamps_s` localization.
    """
    tub = encode_tubelets(model, device, dtype, video_btchw)  # [T/2, D]
    tub_norm = F.normalize(tub, dim=-1)
    t_n = tub_norm.shape[0]

    # Pairwise consecutive tubelet cosine distance (latent velocity)
    vel = 1.0 - (tub_norm[1:] * tub_norm[:-1]).sum(dim=-1)  # [T/2 - 1]
    med = vel.median().item()
    mad = (vel - med).abs().median().item()
    spike_thresh = max(med + 4.5 * max(mad, 0.015), 0.22)

    glitches: List[float] = []
    for i, v in enumerate(vel.tolist()):
        if v > spike_thresh:
            ts = round(((i + 1) / max(t_n, 1)) * dur, 2)
            glitches.append(ts)

    # Predictor surprise (when model exposes `.predictor`)
    pred_surprise = None
    if hasattr(model, "predictor") and t_n >= 8:
        try:
            x = video_btchw.to(device=device, dtype=dtype)
            total_tokens = (t_n) * (IMG_SIZE // 16) * (IMG_SIZE // 16)
            split = total_tokens // 2
            ctx_mask = torch.arange(0, split, device=device).unsqueeze(0)
            tgt_mask = torch.arange(split, total_tokens, device=device).unsqueeze(0)
            pred_out = model(
                pixel_values_videos=x,
                context_mask=[ctx_mask],
                target_mask=[tgt_mask],
            )
            if hasattr(pred_out, "predictor_output") and pred_out.predictor_output is not None:
                pred_tok = F.normalize(pred_out.predictor_output.last_hidden_state.float(), dim=-1)
                full_tok = F.normalize(
                    model(pixel_values_videos=x).last_hidden_state.float()[:, split:, :],
                    dim=-1,
                )
                if pred_tok.shape == full_tok.shape:
                    pred_surprise = (1.0 - (pred_tok * full_tok).sum(dim=-1)).mean().item()
        except Exception:
            pred_surprise = None

    # Blend predictor surprise (when present) with latent velocity smoothness
    mean_vel = vel.mean().item()
    raw_surprise = pred_surprise if pred_surprise is not None else mean_vel
    # Calibrated monotonic mapping into [0, 1] (lower surprise -> closer to 1.0)
    physics_score = max(0.0, min(1.0, 1.0 - (raw_surprise * 1.35) - 0.08 * len(glitches)))
    flags: List[str] = []
    if glitches:
        flags.append("physics_spike")
    return round(physics_score, 3), round(raw_surprise, 4), glitches, flags, tub_norm


def temporal_delta_alignment(ref_tub: torch.Tensor, cand_tub: torch.Tensor) -> float:
    """
    Texture-invariant motion comparison in V-JEPA 2 latent space:
    Correlate the upper triangles of each clip's temporal self-similarity matrix (SSM),
    which cancels out static appearance/lighting differences between Blender clay and H3.
    """
    n = min(ref_tub.shape[0], cand_tub.shape[0])
    if n < 3:
        return 0.5
    r = ref_tub[:n]
    c = cand_tub[:n]
    ssm_r = r @ r.T
    ssm_c = c @ c.T
    tri = torch.triu_indices(n, n, offset=1)
    vr = ssm_r[tri[0], tri[1]]
    vc = ssm_c[tri[0], tri[1]]
    vr = vr - vr.mean()
    vc = vc - vc.mean()
    denom = (vr.norm() * vc.norm()).item()
    if denom < 1e-6:
        return 0.5
    corr = max(-1.0, min(1.0, (vr * vc).sum().item() / denom))
    return round((corr + 1.0) * 0.5, 3)


def check_auth(authorization: Optional[str]):
    if not AUTH_TOKEN:
        return
    if not authorization or authorization.strip() != f"Bearer {AUTH_TOKEN}":
        raise HTTPException(status_code=401, detail="unauthorized")


@app.get("/health")
def health():
    loaded = _STATE["model"] is not None
    vram_mb = (
        int(torch.cuda.memory_allocated() / (1024 * 1024))
        if torch.cuda.is_available()
        else 0
    )
    return {
        "ok": True,
        "model": MODEL_ID,
        "loaded": loaded,
        "device": "cuda" if torch.cuda.is_available() else "cpu",
        "vram_mb": vram_mb,
    }


@app.post("/v1/score")
async def score(
    video: UploadFile = File(...),
    reference_video: Optional[UploadFile] = File(default=None),
    sample_frames: int = Form(default=32),
    authorization: Optional[str] = Header(default=None),
):
    check_auth(authorization)
    t0 = time.time()
    n_frames = max(16, min(64, int(sample_frames)))
    n_frames = (n_frames // 2) * 2
    model, device, dtype = load_model()

    with tempfile.TemporaryDirectory(prefix="vjepa2-qa-") as td:
        cand_path = os.path.join(td, "candidate.mp4")
        with open(cand_path, "wb") as f:
            f.write(await video.read())
        cand_tensor, dur = decode_letterboxed_rgb(cand_path, n_frames)
        physics_score, surprise_raw, glitches, flags, cand_tub = score_physics(
            model, device, dtype, cand_tensor, dur
        )

        delta_sim = None
        if reference_video is not None:
            ref_path = os.path.join(td, "reference.mp4")
            with open(ref_path, "wb") as f:
                f.write(await reference_video.read())
            ref_tensor, _ = decode_letterboxed_rgb(ref_path, n_frames)
            ref_tub = F.normalize(encode_tubelets(model, device, dtype, ref_tensor), dim=-1)
            delta_sim = temporal_delta_alignment(ref_tub, cand_tub)

    return {
        "ok": True,
        "model": MODEL_ID,
        "inference_ms": int((time.time() - t0) * 1000),
        "physics_score": physics_score,
        "surprise_raw": surprise_raw,
        "delta_motion_similarity": delta_sim,
        "glitch_timestamps_s": glitches,
        "defect_flags": flags,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Imaginarium-RS V-JEPA 2 Tier-1 QA Sidecar")
    parser.add_argument("--host", default="0.0.0.0")
    parser.add_argument("--port", type=int, default=8817)
    parser.add_argument("--preload", action="store_true", help="Load weights before serving")
    args = parser.parse_args()
    if args.preload:
        load_model()
    uvicorn.run(app, host=args.host, port=args.port, log_level="info")
