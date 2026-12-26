#!/usr/bin/env python3
"""
Thin FastAPI sidecar (:8817) for Apache-2.0 Wan-AI/Wan2.2-Animate-2-14B.

Keeps Imaginarium-RS 100% pure Rust with zero Python/PyTorch linkage while enabling
full-body dance & character transfer (10-step distilled checkpoint, CFG=1.0).

Run on a Vast.ai / LAN GPU box:
    pip install -U fastapi uvicorn python-multipart torch diffusers transformers accelerate imageio[ffmpeg]
    python3 scripts/wan_animate2_server.py --host 127.0.0.1 --port 8817 \
        --model Wan-AI/Wan2.2-Animate-2-14B

SSH tunnel back to Imaginarium-RS:
    ssh -N -L 8817:127.0.0.1:8817 root@<vast-host> -p <port>
"""

from __future__ import annotations

import argparse
import hmac
import math
import os
import tempfile
import threading
from pathlib import Path
from typing import Optional

from fastapi import FastAPI, File, Form, Header, HTTPException, UploadFile
from fastapi.responses import Response
import uvicorn

app = FastAPI(title="Imaginarium Wan2.2-Animate-2 Sidecar", version="0.1.0")

_PIPE = None
_LOCK = threading.Lock()
_MODEL_ID = os.environ.get("WAN_ANIMATE_MODEL", "Wan-AI/Wan2.2-Animate-2-14B")
_AUTH_TOKEN = os.environ.get("WAN_ANIMATE_TOKEN", "").strip()
_MAX_UPLOAD_BYTES = 64 * 1024 * 1024
_ALLOWED_IMG_EXTS = {".png", ".jpg", ".jpeg", ".webp"}


def _check_auth(authorization: Optional[str]):
    if not _AUTH_TOKEN:
        return
    expected = f"Bearer {_AUTH_TOKEN}"
    presented = (authorization or "").strip()
    if not hmac.compare_digest(presented.encode("utf-8"), expected.encode("utf-8")):
        raise HTTPException(status_code=401, detail="unauthorized")


def _read_bounded_upload(upload: UploadFile, max_bytes: int, label: str) -> bytes:
    chunks = []
    total = 0
    while True:
        chunk = upload.file.read(1024 * 1024)
        if not chunk:
            break
        total += len(chunk)
        if total > max_bytes:
            raise HTTPException(status_code=413, detail=f"{label} exceeds {max_bytes} byte limit")
        chunks.append(chunk)
    if total == 0:
        raise HTTPException(status_code=400, detail=f"{label} is empty")
    return b"".join(chunks)


def _safe_image_ext(filename: Optional[str]) -> str:
    ext = Path(os.path.basename(filename or "")).suffix.lower()
    return ext if ext in _ALLOWED_IMG_EXTS else ".png"


def _load_pipeline_locked():
    global _PIPE
    if _PIPE is not None:
        return _PIPE
    import torch
    from diffusers import DiffusionPipeline

    dtype = torch.bfloat16 if torch.cuda.is_available() else torch.float32
    pipe = DiffusionPipeline.from_pretrained(_MODEL_ID, torch_dtype=dtype)
    if torch.cuda.is_available():
        pipe.enable_model_cpu_offload()
    _PIPE = pipe
    return _PIPE


@app.get("/health")
def health():
    return {"ok": True, "model": _MODEL_ID, "loaded": _PIPE is not None, "license_tier": "apache2"}


@app.post("/v1/animate")
def animate(
    prompt: str = Form(""),
    width: int = Form(1280),
    height: int = Form(704),
    num_frames: int = Form(121),
    num_inference_steps: int = Form(10),
    guidance_scale: float = Form(1.0),
    seed: Optional[int] = Form(None),
    reference_image: UploadFile = File(...),
    driving_video: UploadFile = File(...),
    authorization: Optional[str] = Header(default=None),
):
    _check_auth(authorization)
    if not math.isfinite(guidance_scale) or guidance_scale < 0.0 or guidance_scale > 20.0:
        raise HTTPException(status_code=400, detail="invalid guidance_scale")
    width = max(256, min(1920, int(width) & ~15))
    height = max(256, min(1088, int(height) & ~15))
    num_frames = max(17, min(241, int(num_frames)))
    num_inference_steps = max(1, min(60, int(num_inference_steps)))

    img_bytes = _read_bounded_upload(reference_image, _MAX_UPLOAD_BYTES, "reference_image")
    vid_bytes = _read_bounded_upload(driving_video, _MAX_UPLOAD_BYTES, "driving_video")
    img_ext = _safe_image_ext(reference_image.filename)

    try:
        import torch
        from diffusers.utils import export_to_video, load_image, load_video
    except Exception as exc:
        raise HTTPException(status_code=500, detail=f"missing diffusers/torch runtime: {exc}")

    with tempfile.TemporaryDirectory(prefix="wan_animate2_") as tmp:
        tmp_dir = Path(tmp)
        # Never trust client directory/basename paths — strictly use sanitized static stems.
        img_path = tmp_dir / f"character{img_ext}"
        vid_path = tmp_dir / "driving.mp4"
        out_path = tmp_dir / "out.mp4"

        img_path.write_bytes(img_bytes)
        vid_path.write_bytes(vid_bytes)

        with _LOCK:
            pipe = _load_pipeline_locked()
            image = load_image(str(img_path))
            video_frames = load_video(str(vid_path))
            gen = None
            if seed is not None:
                device = "cuda" if torch.cuda.is_available() else "cpu"
                gen = torch.Generator(device=device).manual_seed(int(seed))

            result = pipe(
                image=image,
                video=video_frames,
                prompt=prompt,
                width=width,
                height=height,
                num_frames=num_frames,
                num_inference_steps=num_inference_steps,
                guidance_scale=float(guidance_scale),
                generator=gen,
            )
            frames = result.frames[0] if hasattr(result, "frames") else result[0]
            export_to_video(frames, str(out_path), fps=24)
            mp4_bytes = out_path.read_bytes()

    return Response(content=mp4_bytes, media_type="video/mp4")


def main():
    global _MODEL_ID
    parser = argparse.ArgumentParser(description="Wan2.2-Animate-2-14B FastAPI sidecar (:8817)")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8817)
    parser.add_argument("--model", default=_MODEL_ID)
    parser.add_argument("--preload", action="store_true")
    args = parser.parse_args()
    if args.host not in ("127.0.0.1", "localhost", "::1") and not _AUTH_TOKEN:
        raise SystemExit(
            f"Refusing non-loopback bind {args.host}:{args.port} without WAN_ANIMATE_TOKEN set"
        )
    _MODEL_ID = args.model
    if args.preload:
        with _LOCK:
            _load_pipeline_locked()
    uvicorn.run(app, host=args.host, port=args.port)


if __name__ == "__main__":
    main()
