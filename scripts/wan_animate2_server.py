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

import argparse
import os
import tempfile
from pathlib import Path
from typing import Optional

from fastapi import FastAPI, File, Form, HTTPException, UploadFile
from fastapi.responses import Response
import uvicorn

app = FastAPI(title="Imaginarium Wan2.2-Animate-2 Sidecar", version="0.1.0")

_PIPE = None
_MODEL_ID = os.environ.get("WAN_ANIMATE_MODEL", "Wan-AI/Wan2.2-Animate-2-14B")


def _load_pipeline():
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
async def animate(
    prompt: str = Form(""),
    width: int = Form(1280),
    height: int = Form(704),
    num_frames: int = Form(121),
    num_inference_steps: int = Form(10),
    guidance_scale: float = Form(1.0),
    seed: Optional[int] = Form(None),
    reference_image: UploadFile = File(...),
    driving_video: UploadFile = File(...),
):
    try:
        import torch
        from diffusers.utils import export_to_video, load_image, load_video
    except Exception as exc:
        raise HTTPException(status_code=500, detail=f"missing diffusers/torch runtime: {exc}")

    with tempfile.TemporaryDirectory(prefix="wan_animate2_") as tmp:
        tmp_dir = Path(tmp)
        img_path = tmp_dir / (reference_image.filename or "character.png")
        vid_path = tmp_dir / (driving_video.filename or "driving.mp4")
        out_path = tmp_dir / "out.mp4"

        img_path.write_bytes(await reference_image.read())
        vid_path.write_bytes(await driving_video.read())

        pipe = _load_pipeline()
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
            width=int(width),
            height=int(height),
            num_frames=int(num_frames),
            num_inference_steps=int(num_inference_steps),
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
    _MODEL_ID = args.model
    if args.preload:
        _load_pipeline()
    uvicorn.run(app, host=args.host, port=args.port)


if __name__ == "__main__":
    main()
