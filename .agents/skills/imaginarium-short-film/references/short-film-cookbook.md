# Short-Film, Talking-Character & Multi-Track Cookbook

## 1. Aspect Ratio Presets by Platform

| Platform / Vibe | `aspect_ratio` | Recommended Canvas (`width × height`) | Subtitle `y` (negative = bottom margin) |
|---|---|---|---|
| **X / Reels / YouTube Shorts (Vertical)** | `9:16` | `720 × 1280` (or `1080 × 1920`) | `y: -180`, `fontsize: 40`, `bg_box: true` |
| **X Feed Square / Album Vignette** | `1:1` | `1024 × 1024` (or `720 × 720`) | `y: -64`, `fontsize: 34`, `bg_box: true` |
| **YouTube / Standard Cinema** | `16:9` | `1280 × 720` (or `1920 × 1080`) | `y: -52`, `fontsize: 32`, `bg_box: true` |
| **Anamorphic Cinema / Prestige Short** | `21:9` | `1456 × 624` | `y: -44`, `fontsize: 30`, `bg_box: true` |

### Edge-to-Edge Pre-Crop for Vertical `9:16` H3 Clips (Zero Top/Bottom Bars!)
Self-hosted `minimax-h3-omni` outputs `9:16` on its 32-pixel DiT grid as **`768×1344`** (`AR 0.5714`), whereas standard `9:16` canvases (`720×1280` or `1080×1920`) are `AR 0.5625`. Because `craft_video` pads rather than crops, pre-crop `768×1344` edge-to-edge before mastering:

```bash
# Target 1080x1920 (swap to 720:1280 for 720p Shorts)
ffmpeg -v error -y -i "$RAW_H3_916_MP4" \
  -vf "scale=1080:1920:force_original_aspect_ratio=increase:flags=lanczos,crop=1080:1920,fps=24,format=yuv420p" \
  -c:v libx264 -preset veryfast -crf 14 -c:a copy "$CROPPED_916_MP4"
imaginarium library import "$CROPPED_916_MP4" --json
```

---

## 2. Talking-Character + Blender 3D Parallax `VideoTimeline` v1.1 Example

Combines **Blender 5.2 `parallax_3d` opening (`$0`)**, **MiniMax H3 Lip-Sync talking shot (exact `in_s: 0.0`, synced 32 kHz voice kept live at `0.0 dB` or clean VO in `audio_tracks`)**, **Blender `emblem_3d` closing medallion (`$0`)**, **ducked Sonus instrumental score (`-16 dB`)**, **`style.default_transition` micro-dips**, and **auto-centered `bg_box` subtitles**:

```json
{
  "version": 1,
  "width": 1456,
  "height": 624,
  "fps": 24,
  "video_fade_in_s": 0.8,
  "video_fade_out_s": 1.6,
  "audio_fade_in_s": 0.3,
  "audio_fade_out_s": 2.0,
  "style": {
    "caption_fontsize": 30,
    "caption_color": "#ECE8DE",
    "card_bg": "#06070A",
    "loudnorm": true,
    "default_transition": { "kind": "dip_black", "dur_s": 0.24 }
  },
  "music": {
    "job_id": "<sonus_instrumental_score_job_id>",
    "in_s": 0.0,
    "start_s": 0.0,
    "gain_db": -16.0,
    "fade_in_s": 0.8,
    "fade_out_s": 2.0
  },
  "audio_tracks": [
    {
      "job_id": "library:<vo_opening_line_id>",
      "start_s": 0.8,
      "gain_db": 0.0,
      "fade_in_s": 0.04,
      "fade_out_s": 0.08
    },
    {
      "job_id": "library:<vo_lipsync_line_id>",
      "start_s": 6.0,
      "gain_db": 0.0,
      "fade_in_s": 0.02,
      "fade_out_s": 0.06
    }
  ],
  "overlays": [
    {
      "text": "The copper line still remembers your frequency.",
      "start_s": 0.8,
      "end_s": 5.4,
      "x": -1,
      "y": -44,
      "bg_box": true
    },
    {
      "text": "Even when the glass between us goes dark.",
      "start_s": 6.0,
      "end_s": 13.8,
      "x": -1,
      "y": -44,
      "bg_box": true
    }
  ],
  "clips": [
    {
      "kind": "clip",
      "job_id": "<blender_parallax_3d_opening_id>",
      "in_s": 0.0,
      "out_s": 6.0,
      "gain_db": -96.0
    },
    {
      "kind": "clip",
      "job_id": "<h3_lipsync_cropped_1456x624_id>",
      "in_s": 0.0,
      "out_s": 8.0,
      "gain_db": -96.0
    },
    {
      "kind": "clip",
      "job_id": "<blender_emblem_3d_outro_id>",
      "in_s": 0.0,
      "out_s": 5.5,
      "gain_db": -96.0,
      "transition": { "kind": "dip_black", "dur_s": 0.45 }
    }
  ],
  "note": "CASTOR Talking Transmission"
}
```

> Notice clip #2 (`h3_lipsync_cropped_1456x624_id`): its `start_master` is `6.0s` (exact because `default_transition: dip_black` is zero-overlap!), matching `vo_lipsync_line_id`'s `start_s: 6.0` to **0.000 ms**!

---

## 3. Voiceover Synthesis CLI & MCP Cheat Sheet

### Google Gemini 3.8 Flash TTS (Acting-Directed, ~$0.018 / 1k chars)
```bash
imaginarium audio speak \
  -t "The copper line still remembers your frequency. <short pause> Even when the glass goes dark." \
  --model gemini-tts \
  --voice Despina \
  --style "hushed, intimate midnight radio whisper, warm melancholic restraint"
```
*(Put acting direction ONLY in `--style` — sent in `speechMetadata.style`, never read aloud! Put point-in-time events in `-t` with `<short pause>`, `<long pause>`, `<breath>`, `<sigh>`.)*

### xAI Grok Voice TTS ($0.015 / 1k chars, inline stage tags)
```bash
imaginarium audio speak \
  -t "The copper line is humming again. [pause] [whisper] Do you hear the static between worlds?" \
  --model grok-tts \
  --voice eve \
  --lang en \
  --format wav
```

### Local Offline TTS ($0.00 — ApexOS Kokoro-82M or Kyutai Pocket-TTS)
```bash
# Default http://127.0.0.1:8770/synth (ApexOS apex-tts Kokoro)
imaginarium audio speak -t "Signal locked." --model local-tts --voice af_sky

# Or OpenAI-compatible Kyutai Pocket-TTS / Kokoro-FastAPI:
IMAGINARIUM_LOCAL_TTS_URL=http://127.0.0.1:8000/v1/audio/speech \
  imaginarium audio speak -t "Signal locked." --model local-tts --voice castor_clone
```

### Padding Short VO Clips (`< 5.0s`) for `minimax-h3-lipsync`
MiniMax H3 Lip-Sync requires audio `>= 5.0s`. Pad a `3.8s` line cleanly to `5.4s` (`0.6s` head + `1.0s` tail silence):
```bash
ffmpeg -v error -y -i line.wav -af "adelay=600|600,apad=pad_dur=1.0" -t 5.4 line_padded.wav
imaginarium library import line_padded.wav --json
```

---

## 4. Final Stream QC (`ffprobe`)

```bash
ffprobe -v error \
  -show_entries format=duration,size,bit_rate \
  -show_entries stream=codec_type,codec_name,profile,pix_fmt,width,height,r_frame_rate,channels,sample_rate \
  -of default=noprint_wrappers=1 "<output.mp4>"
```
Verify: `codec_name=h264`, `profile=High`, `pix_fmt=yuv420p`, exact target resolution & `24/1` fps, `codec_name=aac` (`channels=2`), and total duration matches your final VO cue + outro tail.
