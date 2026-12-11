#!/usr/bin/env python3
"""Headless FastAPI server for Stability AI Stable Audio 3.0 (`small-sfx`, `small-music`, `medium`).

Designed for Imaginarium-RS (`POST /v1/audio/generate` + `GET /health` on default port 8816):
- Works on CPU laptops (`small-sfx` / `small-music`, ~1.7-2.4 GB RAM) AND CUDA GPUs (`medium`, ~6.5 GB VRAM).
- Supports JSON requests AND `multipart/form-data` (`payload` JSON + `init_audio` / `inpaint_audio` file upload).
- Returns a single `audio/wav` when `batch_size == 1`, or `multipart/mixed` of 44.1 kHz stereo WAVs when `batch_size > 1`.
- Lazy-loads models on demand (or preloads via `--preload small-sfx,medium`) and warns loudly if `medium` runs without `flash_attn`.
"""

from __future__ import annotations

import argparse
import gc
import io
import json
import os
import tempfile
import threading
import time
import uuid
from collections import OrderedDict
from typing import Any

import numpy as np
import soundfile as sf
import torch
import torchaudio
import uvicorn
from fastapi import FastAPI, HTTPException, Request
from fastapi.responses import JSONResponse, Response

VALID_MODELS = {
    "small-sfx",
    "small-music",
    "medium",
    "small-sfx-base",
    "small-music-base",
    "medium-base",
}

app = FastAPI(title="Imaginarium Stable Audio 3 Server")

_LOCK = threading.Lock()
_MODELS: OrderedDict[str, Any] = OrderedDict()
_DEVICE = "cpu"
_HAS_FLASH_ATTN = False
_AUTH_TOKEN: str | None = None
_MAX_LOADED = 0


def _detect_flash_attn() -> bool:
    try:
        from flash_attn import flash_attn_func  # noqa: F401

        return True
    except Exception:
        return False


def _get_model(slug: str) -> Any:
    if slug not in VALID_MODELS:
        raise HTTPException(status_code=400, detail=f"unsupported model '{slug}' (valid: {sorted(VALID_MODELS)})")
    if slug in _MODELS:
        _MODELS.move_to_end(slug)
        return _MODELS[slug]
    with _LOCK:
        if slug in _MODELS:
            _MODELS.move_to_end(slug)
            return _MODELS[slug]
        if _MAX_LOADED > 0:
            while len(_MODELS) >= _MAX_LOADED:
                evicted_slug, _ = _MODELS.popitem(last=False)
                print(f"[sa3_server] evicted '{evicted_slug}' to honor --max-loaded={_MAX_LOADED}", flush=True)
            gc.collect()
            if _DEVICE == "cuda":
                torch.cuda.empty_cache()
        if slug.startswith("medium") and _DEVICE == "cuda" and not _HAS_FLASH_ATTN:
            print(
                "[sa3_server] WARNING: `medium` requires Flash Attention 2 (`flash-attn`) on CUDA "
                "or audio may contain static glitch noise!",
                flush=True,
            )
        from stable_audio_3 import StableAudioModel

        t0 = time.monotonic()
        print(f"[sa3_server] loading Stable Audio 3 '{slug}' on device={_DEVICE}...", flush=True)
        model = StableAudioModel.from_pretrained(slug, device=_DEVICE)
        dt = time.monotonic() - t0
        print(f"[sa3_server] loaded '{slug}' in {dt:.1f}s", flush=True)
        _MODELS[slug] = model
        return model


def _tensor_to_wav_bytes(tensor: torch.Tensor, sample_rate: int) -> bytes:
    arr = tensor.detach().float().cpu().clamp(-1.0, 1.0).numpy()
    if arr.ndim == 2:
        # [channels, samples] -> [samples, channels]
        arr = arr.T
    buf = io.BytesIO()
    sf.write(buf, arr, sample_rate, format="WAV", subtype="PCM_16")
    return buf.getvalue()


def _load_audio_tuple(raw: bytes) -> tuple[int, torch.Tensor]:
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
        tmp.write(raw)
        tmp_path = tmp.name
    try:
        waveform, sr = torchaudio.load(tmp_path)
        return (int(sr), waveform)
    finally:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass


def _check_auth(req: Request) -> None:
    if not _AUTH_TOKEN:
        return
    hdr = req.headers.get("authorization", "")
    if hdr != f"Bearer {_AUTH_TOKEN}":
        raise HTTPException(status_code=401, detail="unauthorized")


@app.get("/health")
async def health() -> JSONResponse:
    return JSONResponse(
        {
            "status": "ok",
            "device": _DEVICE,
            "flash_attn": _HAS_FLASH_ATTN,
            "loaded_models": sorted(_MODELS.keys()),
        }
    )


@app.post("/v1/audio/generate")
async def generate(req: Request) -> Response:
    _check_auth(req)
    ct = (req.headers.get("content-type") or "").lower()
    init_audio = None
    inpaint_audio = None

    if ct.startswith("multipart/form-data"):
        form = await req.form()
        raw_payload = form.get("payload")
        if not raw_payload:
            raise HTTPException(status_code=400, detail="multipart request missing 'payload' JSON field")
        try:
            body = json.loads(str(raw_payload))
        except Exception as exc:
            raise HTTPException(status_code=400, detail=f"invalid payload JSON: {exc}") from exc
        if "init_audio" in form and hasattr(form["init_audio"], "read"):
            init_audio = _load_audio_tuple(await form["init_audio"].read())
        if "inpaint_audio" in form and hasattr(form["inpaint_audio"], "read"):
            inpaint_audio = _load_audio_tuple(await form["inpaint_audio"].read())
    else:
        try:
            body = await req.json()
        except Exception as exc:
            raise HTTPException(status_code=400, detail=f"invalid JSON body: {exc}") from exc

    slug = str(body.get("model") or "small-sfx").strip()
    prompt = str(body.get("prompt") or "").strip()
    if not prompt:
        raise HTTPException(status_code=400, detail="prompt cannot be empty")

    max_dur = 380.0 if slug.startswith("medium") else 120.0
    duration = float(body.get("duration") or 5.0)
    duration = max(1.0, min(max_dur, duration))
    steps = max(1, min(100, int(body.get("steps") or 8)))
    cfg_scale = float(body.get("cfg_scale") if body.get("cfg_scale") is not None else 1.0)
    seed = int(body.get("seed") if body.get("seed") is not None else -1)
    batch_size = max(1, min(8, int(body.get("batch_size") or 1)))
    negative_prompt = body.get("negative_prompt")
    init_noise_level = float(body.get("init_noise_level") if body.get("init_noise_level") is not None else 1.0)
    inpaint_start = body.get("inpaint_mask_start_seconds")
    inpaint_end = body.get("inpaint_mask_end_seconds")

    model = _get_model(slug)
    sample_size = model.model_config["sample_size"]
    sample_rate = int(model.model.sample_rate)

    t0 = time.monotonic()
    with _LOCK:
        audio = model.generate(
            prompt=prompt,
            negative_prompt=negative_prompt,
            duration=duration,
            steps=steps,
            cfg_scale=cfg_scale,
            seed=seed,
            batch_size=batch_size,
            sample_size=sample_size,
            init_audio=init_audio,
            init_noise_level=init_noise_level,
            inpaint_audio=inpaint_audio,
            inpaint_mask_start_seconds=inpaint_start,
            inpaint_mask_end_seconds=inpaint_end,
        )
    elapsed = time.monotonic() - t0
    print(
        f"[sa3_server] generated slug={slug} dur={duration:.1f}s batch={batch_size} "
        f"steps={steps} seed={seed} in {elapsed:.2f}s",
        flush=True,
    )

    wavs = [_tensor_to_wav_bytes(audio[i], sample_rate) for i in range(batch_size)]
    if len(wavs) == 1:
        return Response(content=wavs[0], media_type="audio/wav")

    boundary = f"sa3_{uuid.uuid4().hex}"
    chunks: list[bytes] = []
    for idx, w in enumerate(wavs):
        chunks.append(
            f"--{boundary}\r\n"
            f"Content-Type: audio/wav\r\n"
            f'Content-Disposition: attachment; filename="take_{idx:02d}.wav"\r\n'
            f"\r\n".encode("ascii")
        )
        chunks.append(w)
        chunks.append(b"\r\n")
    chunks.append(f"--{boundary}--\r\n".encode("ascii"))
    return Response(
        content=b"".join(chunks),
        media_type=f"multipart/mixed; boundary={boundary}",
    )


def main() -> None:
    global _DEVICE, _HAS_FLASH_ATTN, _AUTH_TOKEN, _MAX_LOADED
    parser = argparse.ArgumentParser(description="Imaginarium-RS Stable Audio 3.0 HTTP server")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8816)
    parser.add_argument("--device", default="auto", choices=["auto", "cpu", "cuda", "mps"])
    parser.add_argument(
        "--preload",
        default="",
        help="Comma-separated model slugs to preload at startup (e.g. small-sfx or medium,small-sfx)",
    )
    parser.add_argument(
        "--max-loaded",
        type=int,
        default=-1,
        help="Max resident models in RAM/VRAM (-1 = auto: 1 on CPU, unlimited on CUDA; 0 = unlimited)",
    )
    parser.add_argument("--token", default=os.environ.get("STABLE_AUDIO_TOKEN", ""))
    args = parser.parse_args()

    if args.device == "auto":
        _DEVICE = "cuda" if torch.cuda.is_available() else "cpu"
    else:
        _DEVICE = args.device
    _MAX_LOADED = (1 if _DEVICE == "cpu" else 0) if args.max_loaded < 0 else args.max_loaded
    _HAS_FLASH_ATTN = _detect_flash_attn()
    _AUTH_TOKEN = args.token.strip() or None

    print(
        f"[sa3_server] starting on http://{args.host}:{args.port} device={_DEVICE} "
        f"flash_attn={_HAS_FLASH_ATTN} max_loaded={_MAX_LOADED}",
        flush=True,
    )
    for slug in [s.strip() for s in args.preload.split(",") if s.strip()]:
        _get_model(slug)

    uvicorn.run(app, host=args.host, port=args.port, log_level="info")


if __name__ == "__main__":
    main()
