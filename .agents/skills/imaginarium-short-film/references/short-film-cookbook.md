# Short-Film & Narrated Storytelling Cookbook

## 1. Aspect Ratio Presets by Platform

| Platform / Vibe | `aspect_ratio` | Recommended Canvas (`width × height`) | Subtitle `y` (negative = bottom margin) |
|---|---|---|---|
| **X / Reels / YouTube Shorts (Vertical)** | `9:16` | `720 × 1280` (or `1080 × 1920`) | `y: -180`, `fontsize: 40`, `bg_box: true` |
| **X Feed Square / Album Vignette** | `1:1` | `1024 × 1024` (or `720 × 720`) | `y: -64`, `fontsize: 34`, `bg_box: true` |
| **YouTube / Standard Cinema** | `16:9` | `1280 × 720` (or `1920 × 1080`) | `y: -52`, `fontsize: 32`, `bg_box: true` |
| **Anamorphic Cinema / Prestige Short** | `21:9` | `1456 × 624` | `y: -44`, `fontsize: 30`, `bg_box: true` |

---

## 2. Multi-Track Narrated Short-Film `VideoTimeline` v1 Example

Combines **2.5D NB3 parallax opening**, **Video 1.5 morph shot**, **staggered VO cues in `audio_tracks`**, **ducked Sonus instrumental score in `music`**, **transparent RGBA watermark**, and **auto-centered `bg_box` cinema subtitles**:

```json
{
  "version": 1,
  "width": 1280,
  "height": 720,
  "fps": 24,
  "video_fade_in_s": 0.8,
  "video_fade_out_s": 1.5,
  "audio_fade_in_s": 0.4,
  "audio_fade_out_s": 2.0,
  "style": {
    "caption_fontsize": 32,
    "caption_color": "#ECE8DE",
    "card_bg": "#0A0D13",
    "loudnorm": true
  },
  "music": {
    "job_id": "<sonus_instrumental_score_job_id>",
    "in_s": 0.0,
    "start_s": 0.0,
    "gain_db": -15.0,
    "fade_in_s": 1.0,
    "fade_out_s": 2.2
  },
  "audio_tracks": [
    {
      "job_id": "library:<vo_line_1_job_id>",
      "start_s": 0.8,
      "gain_db": 0.0,
      "fade_in_s": 0.04,
      "fade_out_s": 0.08
    },
    {
      "job_id": "library:<vo_line_2_job_id>",
      "start_s": 6.4,
      "gain_db": 0.0,
      "fade_in_s": 0.04,
      "fade_out_s": 0.08
    }
  ],
  "overlays": [
    {
      "text": "The copper line still remembers your frequency.",
      "start_s": 0.8,
      "end_s": 5.2,
      "x": -1,
      "y": -52,
      "bg_box": true
    },
    {
      "text": "Even when the glass between us goes dark.",
      "start_s": 6.4,
      "end_s": 11.4,
      "x": -1,
      "y": -52,
      "bg_box": true
    }
  ],
  "image_overlays": [
    {
      "job_id": "library:<nb3_decompose_id>#2",
      "start_s": 0.0,
      "end_s": 5.5,
      "x": -20,
      "x_end": 25,
      "y": 0,
      "opacity": 0.85,
      "fade_out_s": 0.6
    },
    {
      "job_id": "library:<transparent_emblem_id>#0",
      "start_s": 0.5,
      "end_s": 13.0,
      "x": 1160,
      "y": 24,
      "width": 92,
      "opacity": 0.72,
      "fade_in_s": 0.5,
      "fade_out_s": 1.0
    }
  ],
  "clips": [
    {
      "kind": "still",
      "job_id": "<nb3_decompose_id>",
      "dur_s": 5.8,
      "zoom_from": 1.0,
      "zoom_to": 1.08
    },
    {
      "kind": "clip",
      "job_id": "<video_15_morph_shot_id>",
      "in_s": 0.083,
      "out_s": 7.583,
      "gain_db": -96.0,
      "transition": { "kind": "dissolve", "dur_s": 0.5 }
    }
  ],
  "note": "CASTOR Transmission #01"
}
```

---

## 3. Voiceover Synthesis CLI & MCP Cheat Sheet

### Google Gemini 3.8 Flash TTS (Acting-Directed, ~$0.018 / 1k chars)
```bash
imaginarium audio speak \
  -t "The copper line still remembers your frequency." \
  --model gemini-tts \
  --voice Aoede \
  --style "Speak softly, breathy, intimate midnight radio voice, slight melancholy"
```

### xAI Grok Voice TTS ($0.015 / 1k chars, inline stage tags)
```bash
imaginarium audio speak \
  -t "The copper line is humming again. [pause] Do you hear the static between worlds?" \
  --model grok-tts \
  --voice eve \
  --lang en \
  --format wav
```

### Local Offline TTS ($0.00 — ApexOS Kokoro-82M or Kyutai Pocket-TTS)
```bash
# Uses http://127.0.0.1:8770/synth by default (ApexOS apex-tts Kokoro)
imaginarium audio speak -t "Signal locked." --model local-tts --voice af_sky

# Or point at a local Kyutai Pocket-TTS / Kokoro-FastAPI OpenAI-compatible server:
IMAGINARIUM_LOCAL_TTS_URL=http://127.0.0.1:8000/v1/audio/speech \
  imaginarium audio speak -t "Signal locked." --model local-tts --voice castor_clone
```

---

## 4. Final Stream QC (`ffprobe`)

```bash
ffprobe -v error -show_entries format=duration -show_entries stream=codec_type,codec_name,profile,pix_fmt,width,height,channels,sample_rate -of default=noprint_wrappers=1 "<output.mp4>"
```
Verify: `codec_name=h264`, `profile=High`, `pix_fmt=yuv420p`, `codec_name=aac` (`channels=2`), and total duration matches your last VO cue + outro pad!
