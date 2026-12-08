# Music-Video Production Cookbook (Recipes & QC One-Liners)

## 1. Complete `VideoTimeline` v1 Music-Video Skeleton

```json
{
  "version": 1,
  "width": 1456,
  "height": 624,
  "fps": 24,
  "video_fade_in_s": 1.0,
  "video_fade_out_s": 2.5,
  "audio_fade_in_s": 0.0,
  "audio_fade_out_s": 2.5,
  "style": {
    "caption_fontsize": 34,
    "caption_color": "#f3e8d8",
    "card_bg": "#06070a",
    "letterbox_frac": 0.0,
    "loudnorm": true
  },
  "music": {
    "job_id": "<AUDIO_JOB_ID>",
    "in_s": 0.0,
    "start_s": 0.0,
    "gain_db": 0.0,
    "fade_in_s": 0.0,
    "fade_out_s": 2.5
  },
  "clips": [
    {
      "kind": "clip",
      "job_id": "<SHOT_01_INTRO_LITE>",
      "in_s": 0.083,
      "out_s": 8.083,
      "speed": 1.0,
      "gain_db": -96.0
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_02_VERSE_HERO>",
      "in_s": 0.083,
      "out_s": 7.583,
      "speed": 1.0,
      "gain_db": -96.0,
      "transition": { "kind": "dip_black", "dur_s": 0.4 }
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_03_CHORUS_DROP>",
      "in_s": 0.083,
      "out_s": 6.583,
      "speed": 1.0,
      "gain_db": -96.0,
      "transition": { "kind": "flash_white", "dur_s": 0.3 }
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_04_BRIDGE_A>",
      "in_s": 0.083,
      "out_s": 8.683,
      "speed": 1.0,
      "gain_db": -96.0,
      "transition": { "kind": "cut" }
    },
    {
      "kind": "clip",
      "job_id": "<SHOT_05_BRIDGE_B>",
      "in_s": 0.083,
      "out_s": 8.083,
      "speed": 1.0,
      "gain_db": -96.0,
      "transition": { "kind": "dissolve", "dur_s": 0.6 }
    }
  ],
  "note": "Master cut v1 — 21:9 anamorphic, beat-locked, loudnorm"
}
```

> Notice Shot 04 above: because Shot 05 uses an overlapping `dissolve` (`dur_s: 0.6`), Shot 04's span is extended by `+0.6s` (`8.683 - 0.083 = 8.6s` instead of `8.0s`) so Shot 05 ends on the exact downstream downbeat!

---

## 2. Budget Sanity Calculator (xAI 720p Hybrid Split)

For a **210-second (3m 30s)** track (~27 shots, ~8s avg generated duration with +1s trim slack):

| Component | Qty | Model | Approx. Cost |
|---|---|---|---|
| Master Visual Bible & Shot Plates | ~10 stills | `grok-imagine-image-2.0` (`1.5k`) | ~$0.40–$0.70 |
| Hero Shots (40% of video, ~100s gen) | ~11 clips | `grok-imagine-video-1.5` (`720p`) | ~$5.00–$8.00 |
| B-Roll / Establishing (60%, ~140s gen) | ~16 clips | `grok-imagine-video-1.5-lite` (`720p`) | ~$4.20–$5.00 |
| Re-roll buffer (~10–15% for QC) | ~3 clips | `1.5` / `1.5-lite` | ~$1.50–$2.50 |
| Audio Analysis + Frame Extract + Craft | unlimited | Local pure-Rust / ffmpeg | **$0.00** |
| **Total** | | | **~$12–$18** |

Always call `imaginarium_estimate` for live per-model rates before starting a run.

---

## 3. Contact-Sheet Visual QC Script (Stage 4)

Given a directory or list of library MP4 paths, extract 3 frames (start +0.2s, mid, end -0.2s) per shot and tile them into one inspectable PNG contact sheet:

```bash
# Example: build /tmp/qc_contact_sheet.png from an ordered list of MP4 paths in /tmp/shots.txt
python3 - <<'PY'
import subprocess, pathlib, math

shots = [l.strip() for l in open("/tmp/shots.txt") if l.strip()]
tmp = pathlib.Path("/tmp/qc_thumbs")
tmp.mkdir(parents=True, exist_ok=True)

strips = []
for idx, mp4 in enumerate(shots, 1):
    dur = float(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_entries", "format=duration",
        "-of", "default=nw=1:nk=1", mp4
    ]).decode().strip())
    times = [min(0.2, dur * 0.1), dur * 0.5, max(0.0, dur - 0.2)]
    frames = []
    for k, t in enumerate(times):
        out = tmp / f"s{idx:02d}_{k}.png"
        subprocess.run([
            "ffmpeg", "-y", "-v", "error", "-ss", f"{t:.3f}", "-i", mp4,
            "-frames:v", "1", "-vf", "scale=320:-2", str(out)
        ], check=True)
        frames.append(str(out))
    strip = tmp / f"strip_{idx:02d}.png"
    subprocess.run([
        "ffmpeg", "-y", "-v", "error",
        "-i", frames[0], "-i", frames[1], "-i", frames[2],
        "-filter_complex",
        f"[0:v][1:v][2:v]hstack=inputs=3,drawtext=text='S{idx:02d} ({dur:.1f}s)':x=8:y=8:fontsize=20:fontcolor=yellow:box=1:boxcolor=black@0.65",
        str(strip)
    ], check=True)
    strips.append(str(strip))

cols = 2
rows = math.ceil(len(strips) / cols)
inputs = []
for s in strips:
    inputs += ["-i", s]
subprocess.run([
    "ffmpeg", "-y", "-v", "error", *inputs,
    "-filter_complex", f"xstack=inputs={len(strips)}:layout=" + "|".join(
        f"{(i % cols)*960}_{(i // cols)*160}" for i in range(len(strips))
    ),
    "/tmp/qc_contact_sheet.png"
], check=True)
print("Wrote /tmp/qc_contact_sheet.png")
PY
```

Inspect `/tmp/qc_contact_sheet.png` directly with your image-reading tool to spot visual defects before running `imaginarium_craft_video`.

---

## 4. Final `ffprobe` Stream & Uniformity Verification (Stage 6)

```bash
ffprobe -v error \
  -show_entries format=duration,size,bit_rate \
  -show_entries stream=index,codec_type,codec_name,profile,pix_fmt,width,height,r_frame_rate,sample_rate,channels \
  -of default=noprint_wrappers=1 \
  "/path/to/final_music_video.mp4"
```

Verify:
- Video stream: `codec_name=h264`, `profile=High`, `pix_fmt=yuv420p`, exact target `width` / `height` / `r_frame_rate=24/1`.
- Audio stream: `codec_name=aac`, `channels=2`, `sample_rate=48000` (or `44100`).
- `format.duration` matches the source song duration within `±0.5s`.
