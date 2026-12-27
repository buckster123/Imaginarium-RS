# Music-Video Production Cookbook (HME, Lip-Sync, Zero-Drift Math & QC)

## 1. Stage 1 — Run the 3-Stage Hybrid Musical Engine (`semantic: true`)

Always run this BEFORE slicing audio or planning shots so lip-sync cuts **never split mid-sentence**:

```bash
# CLI (uses existing [google] api_key; default gemini-4-neon ~$0.08-$0.15, or --model gemini-3.8-flash ~$0.02)
# CRITICAL: Use 14.0 for self-hosted minimax-h3-omni / cloud minimax-h3-max Ref2VA (15.0s ceiling!).
#           Use 24.0 ONLY for cloud fal.ai minimax-h3-lipsync (5-900s).
imaginarium audio analyze library:<AUDIO_JOB_ID> \
  --semantic \
  --lyrics-file /abs/path/to/lyrics.txt \
  --style-context "dark Nordic noir — prefer dip_black on dark transitions, flash_white on bright climax drops" \
  --lipsync-max-shot-s 14.0 \
  --json > hme_analysis.json
```

Use `hme_analysis.json`:
- **`lipsync_blocks`** (`has_vocals: true`): feed `[start_s, end_s]` directly into `imaginarium_slice_audio` → `minimax-h3-lipsync` (passing `facial_expression_cue` + `vocal_delivery` in the prompt and selecting the matching **NB3 Emotional Expression Plate**!).
- **`lipsync_blocks`** (`has_vocals: false`): turnarounds, intros, outros → route to Grok `1.5` / `1.5-lite` narrative B-roll, Blender `motion_guide` → `video_edit` V2V, or Blender `audio_reactive` → `video_edit` V2V!
- **`emotional_peaks`**: place `flash_white` (`0.22–0.30s`) drops and Blender-guided `minimax-h3-max` `Ref2VA` orbital showpieces right on peak climaxes!

---

## 2. Pre-Crop Mixed H3 Clips to Edge-to-Edge `21:9` (`1456×624`)

`craft_video` pads (`force_original_aspect_ratio=decrease`) rather than cropping. Pre-crop `minimax-h3-lipsync` (`1536×672`) and `minimax-h3-max` `Ref2VA` (`1344×768`) to exact `1456×624` before mastering so there are **zero** black side borders:

```bash
ffmpeg -v error -y -i "$RAW_H3_MP4" \
  -vf "scale=1456:624:force_original_aspect_ratio=increase:flags=lanczos,crop=1456:624,fps=24,format=yuv420p" \
  -c:v libx264 -preset veryfast -crf 14 -c:a copy "$CROPPED_MP4"
imaginarium library import "$CROPPED_MP4" --json
```

---

## 3. Complete `VideoTimeline` v1.1 Skeleton (Smooth Micro-Dips + Zero Lip-Sync Drift)

```json
{
  "version": 1,
  "width": 1456,
  "height": 624,
  "fps": 24,
  "video_fade_in_s": 1.2,
  "video_fade_out_s": 2.2,
  "audio_fade_in_s": 0.25,
  "audio_fade_out_s": 1.6,
  "style": {
    "caption_fontsize": 30,
    "caption_color": "#F3A74E",
    "card_bg": "#06070a",
    "loudnorm": true,
    "default_transition": { "kind": "dip_black", "dur_s": 0.22 }
  },
  "music": {
    "job_id": "<AUDIO_JOB_ID>",
    "in_s": 0.0,
    "start_s": 0.0,
    "gain_db": 0.0,
    "fade_in_s": 0.2,
    "fade_out_s": 1.6
  },
  "overlays": [
    { "text": "A R T I S T", "start_s": 1.8, "end_s": 6.8, "x": -1, "y": -92, "fontsize": 30, "color": "#F3A74E" },
    { "text": "TRACK TITLE", "start_s": 2.2, "end_s": 6.8, "x": -1, "y": -52, "fontsize": 18, "color": "#D7E2EC" }
  ],
  "clips": [
    {
      "kind": "clip",
      "job_id": "<SHOT_01_INTRO_BROLL>",
      "in_s": 0.083,
      "out_s": 19.916,
      "gain_db": -96.0
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_02_VERSE1_LIPSYNC_CROPPED>",
      "in_s": 0.0,
      "out_s": 20.208,
      "gain_db": -96.0
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_03_CHORUS1_DROP_LIPSYNC>",
      "in_s": 0.0,
      "out_s": 19.458,
      "gain_db": -96.0,
      "transition": { "kind": "flash_white", "dur_s": 0.25 }
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_04_BLENDER_V2V_RINGS>",
      "in_s": 0.042,
      "out_s": 7.625,
      "gain_db": -96.0
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_05_EMBLEM_3D_OUTRO>",
      "in_s": 0.0,
      "out_s": 7.415,
      "gain_db": -96.0,
      "transition": { "kind": "dip_black", "dur_s": 0.50 }
    }
  ],
  "note": "Master cut v1 — 21:9 anamorphic, HME phrase-locked, zero-drift dips, loudnorm"
}
```

> **Zero-Drift Lip-Sync & Transition Rule:**
> - `style.default_transition: { kind: "dip_black", dur_s: 0.22 }` and per-clip `"flash_white"` are **zero-overlap** (`0.000ms` clock drift!).
> - For silky optical morphs (`hblur`, `fade`, `fadewhite`, `smoothleft`), extend the **preceding** clip's `out_s` by `+dur_s` (tail-padding so the overlap absorbs the added tail and the next lip-sync clip's `start_s` moves by `0.000ms`!). Avoid FFmpeg `dissolve` (grainy dithered noise pattern).
> - Keep **`in_s: 0.0`** on every lip-sync & `Ref2VA` clip; use `in_s: 0.083` ONLY on Grok I2V B-roll clips.
> - Snap every segment's `out_s - in_s` to exact `1/24s` frame multiples and verify `abs(cumulative_start - slice_start_s) < 0.040s` before mastering!

---

## 4. Budget Calculator: Cloud Hybrid vs. Self-Hosted Vast.ai Batch

For a **4m 30s (`270s`) singing-to-camera cinema music video**:

| Component | Cloud Hybrid (`fal.ai` + xAI) | Self-Hosted Vast.ai Batch (`studio-h3-96gb`) |
|---|---|---|
| Stage-1/2/3 Hybrid Musical Engine (`gemini-4-neon`) | ~$0.10–$0.15 | ~$0.10–$0.15 |
| NB3 Cover + 6–8 Emotional Expression Plates (`2k`) | ~$0.55 | ~$0.55 |
| Local Blender 5.2 Guides + Visualizers + Emblem 3D | **$0.00** | **$0.00** |
| ~150s MiniMax H3 Lip-Sync + 20s `Ref2VA` Showpieces | ~$13.60 (`fal.ai` @ `$0.08/s`) | **~$1.50–$2.50** (amortized GPU rental!) |
| ~80s xAI Grok `1.5` / `1.5-lite` B-Roll + 2–4 V2V edits | ~$5.00–$8.50 | ~$2.00–$5.00 (or render via H3-Omni `$0`!) |
| Local `craft_video` Mastering + EBU R128 `loudnorm` | **$0.00** | **$0.00** |
| **Total per 4:30 Music Video** | **~$19–$23** | **~$4–$8** (even lower when batching multiple videos/shorts!) |

---

## 5. Contact-Sheet Visual QC Script (Stage 4)

Always inspect a 3-frame strip (`start +0.25s`, `mid`, `end -0.35s`) of EVERY clip before mastering:

```python
import subprocess, pathlib

shots = [("s01", "/path/to/01.mp4"), ("s02", "/path/to/02.mp4")]
tmp = pathlib.Path("/tmp/qc_strips")
tmp.mkdir(parents=True, exist_ok=True)
strips = []
for label, mp4 in shots:
    dur = float(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_entries", "format=duration",
        "-of", "default=nw=1:nk=1", mp4
    ], text=True).strip())
    out = tmp / f"{label}.jpg"
    fc = (
        f"[0:v]trim=start=0.25:duration=0.05,setpts=PTS-STARTPTS,scale=420:180:force_original_aspect_ratio=decrease,pad=420:180:(ow-iw)/2:(oh-ih)/2[a];"
        f"[0:v]trim=start={dur*0.5:.2f}:duration=0.05,setpts=PTS-STARTPTS,scale=420:180:force_original_aspect_ratio=decrease,pad=420:180:(ow-iw)/2:(oh-ih)/2[b];"
        f"[0:v]trim=start={max(0.3,dur-0.35):.2f}:duration=0.05,setpts=PTS-STARTPTS,scale=420:180:force_original_aspect_ratio=decrease,pad=420:180:(ow-iw)/2:(oh-ih)/2[c];"
        f"[a][b][c]hstack=inputs=3,drawtext=text='{label} ({dur:.2f}s)':x=8:y=8:fontsize=20:fontcolor=white:box=1:boxcolor=black@0.7[v]"
    )
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", mp4, "-filter_complex", fc, "-map", "[v]", "-frames:v", "1", "-q:v", "3", str(out)], check=True)
    strips.append(str(out))

subprocess.run(
    ["ffmpeg", "-v", "error", "-y"] + sum([["-i", s] for s in strips], []) +
    ["-filter_complex", f"vstack=inputs={len(strips)}", "-q:v", "3", "/tmp/qc_sheet.jpg"],
    check=True
)
```

### 5b. Exact `5 + 17k` `vLLM-Omni` Audio-Slice Helper & 50 Hz `H1/H2` Lip-Sync QC (Run Before Destroying Vast.ai!)

**Prevent breath-pause stretch BEFORE rendering:** `vLLM-Omni` snaps integer `--duration` (`req_dur_s`) up to `5 + 17k` frames. Always slice `<Audio 1>` (`fully_copy`) to `vllm_h3_exact_window_s(req_dur_s)` (`<= 14.95s`) from `slot_start_s` on the master track, then trim `in_s: 0.0, out_s: slot_dur_s` in `craft_video` (note: in `ffmpeg` `xstack` contact sheets, always write row offsets as `h0+h0`, never `h0*2`!):

```python
import math

def vllm_h3_exact_window_s(req_dur_s: int) -> float:
    frames = 5 + math.ceil((req_dur_s * 24 - 5) / 17) * 17
    return min(14.95, round(frames / 24.0, 4))
```

When self-hosting `FastH3-Omni` with `<Audio 1>: fully_copy`, check that BOTH the first half (`H1`) and second half (`H2`) of every singing clip align to the master vocal slice (`r >= 0.90` zero-lag gate catches internal breath-pause stretches or closed-mouth foley overrides before tearing down the GPU):

```python
import subprocess, numpy as np

def env50(path):
    raw = subprocess.check_output([
        "ffmpeg", "-v", "error", "-i", path, "-ac", "1", "-ar", "8000", "-f", "s16le", "-"
    ])
    x = np.frombuffer(raw, np.int16).astype(np.float32)
    n = (len(x) // 160) * 160
    e = np.sqrt(np.mean(x[:n].reshape(-1, 160) ** 2, axis=1))
    return (e - e.mean()) / (e.std() + 1e-6)

def best_lag_s(ref, gen, max_lag_s=1.5):
    m = min(len(ref), len(gen))
    max_k = int(max_lag_s * 50)
    best_r, best_k = -1.0, 0
    for k in range(-max_k, max_k + 1):
        a = ref[max(0, -k):min(m, m - k)]
        b = gen[max(0, k):min(m, m + k)]
        if len(a) < 50: continue
        r = float(np.dot(a, b) / (np.linalg.norm(a) * np.linalg.norm(b) + 1e-6))
        if r > best_r: best_r, best_k = r, k
    return best_k / 50.0, best_r

# Compare first half (H1) and second half (H2) of each (slice_wav, generated_mp4):
for label, wav, mp4 in [("s01", "/path/slice.wav", "/path/gen.mp4")]:
    r, g = env50(wav), env50(mp4)
    mid = min(len(r), len(g)) // 2
    lag1, corr1 = best_lag_s(r[:mid], g[:mid])
    lag2, corr2 = best_lag_s(r[mid:], g[mid:])
    flag = " ⚠️ DRIFT!" if abs(lag2 - lag1) > 0.12 or min(corr1, corr2) < 0.70 else " OK"
    print(f"{label}: H1 lag={lag1:+.2f}s (r={corr1:.2f}) | H2 lag={lag2:+.2f}s (r={corr2:.2f}){flag}")
```

---

## 6. Final `ffprobe` Stream & Uniformity Verification (Stage 6)

```bash
ffprobe -v error \
  -show_entries format=duration,size,bit_rate \
  -show_entries stream=index,codec_type,codec_name,profile,pix_fmt,width,height,r_frame_rate,sample_rate,channels \
  -of default=noprint_wrappers=1 \
  "/path/to/final_music_video.mp4"
```

Verify: `codec_name=h264`, `profile=High`, `pix_fmt=yuv420p`, exact target `width` / `height` / `r_frame_rate=24/1`, `codec_name=aac` (`channels=2`, `48000 Hz`), and `format.duration` within `±0.3s` of the master audio track.
