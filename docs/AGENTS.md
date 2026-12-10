# Agent integration

## Antigravity CLI / Claude Code / Cursor MCP JSON

Local node (holds whichever provider keys you use — `XAI_API_KEY`, `GEMINI_API_KEY`, `FAL_KEY`, and/or self-hosted `IMAGINARIUM_MINIMAX_OMNI_URL`):

```json
{
  "mcpServers": {
    "imaginarium": {
      "command": "/path/to/imaginarium",
      "args": ["mcp"],
      "env": {
        "XAI_API_KEY": "...",
        "GEMINI_API_KEY": "...",
        "FAL_KEY": "..."
      }
    }
  }
}
```

## Hermes

Local:

```yaml
mcp_servers:
  imaginarium:
    command: imaginarium
    args: [mcp]
    # or: command: imaginarium-mcp
    env:
      XAI_API_KEY: ${XAI_API_KEY}
      # optional:
      # GEMINI_API_KEY: ${GEMINI_API_KEY}
      # IMAGINARIUM_HOME: /home/andre/.local/share/imaginarium
    # Video poll can take minutes — raise tool timeout
    # timeout / tool timeout: 600+
```

Edge thin client → fat node (no upstream keys on edge):

```yaml
mcp_servers:
  imaginarium:
    command: imaginarium
    args: [mcp, --proxy, "http://192.168.0.10:8791"]
    env:
      IMAGINARIUM_TOKEN: ${IMAGINARIUM_TOKEN}
```

Equivalent env-only proxy:

```bash
export IMAGINARIUM_URL=http://fat:8791
export IMAGINARIUM_TOKEN=...
imaginarium mcp
```

## ApexOS `plugins.toml`

```toml
[[plugin]]
id      = "imaginarium"
cmd     = "imaginarium"
args    = ["mcp"]
restart = "always"
# env via agentd env file: XAI_API_KEY=..., GEMINI_API_KEY=...
```

Or fat-node proxy from edge:

```toml
[[plugin]]
id   = "imaginarium"
cmd  = "imaginarium"
args = ["mcp", "--proxy", "http://fat:8791"]
# IMAGINARIUM_TOKEN in env
```

## Tools (19)

| Tool | Purpose |
|---|---|
| `imaginarium_models` | 19-model capability matrix (xAI + Google + `fal.ai` MiniMax H3 + self-hosted `vLLM-Omni` + Local TTS) + live provider credential status |
| `imaginarium_estimate` | rough USD before spend (`kind=image\|video`, resolution-aware up to `8k`) |
| `imaginarium_image_generate` | T2I (`image` / `2.0` / `nb3` (default `nano-banana`) / `nb-2.1` / `nb-lite` / `nb-pro`; `1k`–`8k`; NB3 `background: "transparent"`, `output_format: "svg"`, `thinking_level`, `google_search`, stateful `continue_job`) |
| `imaginarium_image_edit` | multi-reference image edit (up to 14 on Google Nano Banana, 5 on xAI 2.0, 3 on xAI 1.x; NB3 pixel-locked hard binary `mask`, `transparent`, `svg`, `continue_job`; prefer `library:{job_id}`) |
| `imaginarium_image_decompose` | Nano Banana 3 multi-layer scene decomposition → opaque background `#0` + transparent RGBA cutouts `#1..#N` (`library:{job_id}#n`) |
| `imaginarium_image_upscale` | Nano Banana 3 direct super-resolution (`2k` / `4k` / `8k`), preserving RGBA transparency cleanly |
| `imaginarium_video_generate` | T2V / I2V / R2V / Lip-Sync / `Ref2VA` — `1.5` (default), `1.5-lite`, `omni` (Google), `minimax-h3-lipsync` (5s–15m portrait + audio), `minimax-h3-max` / `h3-turbo` (`fal.ai`), `minimax-h3-omni` (self-hosted `vLLM-Omni` on `:8813` via `ApexRouter-RS`), or legacy `video` |
| `imaginarium_video_edit` | V2V prompt-guided video/Blender-guide edit (legacy `model: "video"`, ≤8.4s input, or Google `omni`) |
| `imaginarium_video_extend` | extend clip (`video` 2–10s or Google `omni` 3–10s) |
| `imaginarium_craft_blender` | local `$0` headless Blender 4.2+/5.2 LTS 3D renderer (`parallax_3d`, `motion_guide`, `audio_reactive`, `emblem_3d`) → `library:{job_id}` (run sequentially!) |
| `imaginarium_import_media` | import local MP3/WAV/PNG/JPEG/WebP/MP4 (or base64/data-URL, max 40 MB) into `library:{job_id}` |
| `imaginarium_speech_generate` | synthesize narration/voiceover into `library:{job_id}` (`gemini-tts` acting-directed, `grok-tts` with `[pause]`/`[whisper]`, or free `local-tts` Kokoro/Pocket-TTS) |
| `imaginarium_analyze_audio` | 3-Stage Hybrid Musical Engine: Stage-1 offline pure-Rust DSP (BPM, downbeats, 50 ms stereo `vocal_pauses`, free) + optional `semantic: true` Stage-2/3 (`gemini-4-neon` default / `gemini-3.8-flash`) emitting unbroken stanza `lipsync_blocks`, emotional peaks, and facial/acting cues |
| `imaginarium_slice_audio` | sample-accurate `ffmpeg` audio window trim `[start_s, start_s + duration_s]` → `library:{job_id}` WAV/MP3 for MiniMax H3 Lip-Sync &amp; `Ref2VA` (free) |
| `imaginarium_extract_frame` | extract lossless PNG (`last` / `first` / `timestamp_s`) into `library:{job_id}` for zero-drift shot chaining (free) |
| `imaginarium_craft_video` | local `ffmpeg` assembly up to 96 clips, `style.default_transition` (`dip_black`/`flash_white` zero-overlap), master-clock RGBA `image_overlays`, `music` + ≤32 `audio_tracks`, auto-centered `bg_box` subtitles, and two-pass EBU R128 `loudnorm` (free) |
| `imaginarium_job_status` | one-shot poll (HTTP GET also polls pending video) |
| `imaginarium_job_wait` | block until done (`ping` / `tools/list` stay live) |
| `imaginarium_jobs_list` | recent local jobs (capped at 100) |

### Agent Tips
- **Long video:** prefer `no_wait=true` + `imaginarium_job_status` / `imaginarium_job_wait` when running multiple shots in parallel.
- **Nano Banana 3 power tools:** `nb3` supports true RGBA `background: "transparent"`, pixel-locked hard binary `mask` (base image MUST be opaque RGB; mask MUST be lossless PNG at exact base `w × h` with white `>127` = edit, black `<=127` = keep), multi-layer `imaginarium_image_decompose` (layer `#0` opaque BG + `#1..#N` RGBA cutouts — chain directly into `craft_video` `image_overlays` as `library:<id>#n`), editable layered `output_format: "svg"` (saves `00.svg` with live `<text>` + `01.png` preview; single-turn, no `google_search`), direct `imaginarium_image_upscale` (`2k`/`4k`/`8k`, preserves alpha), and stateful multi-turn `continue_job`.
- **Music-video workflow:** `imaginarium_import_media` (master MP3) → `imaginarium_analyze_audio` → generate 3–4 visual-bible plates (`2.0` or `nb3`) → composite scene plates with `imaginarium_image_edit` → render hero shots on `1.5` (`image` + `reference_images`) and macro/atmosphere shots on `1.5-lite`, chaining continuous shots via `imaginarium_extract_frame(position="last")` → assemble in `imaginarium_craft_video` with clip `gain_db: -100` (silencing AI clip audio so only the master MP3 plays) and `style.loudnorm: true`. Trim `in_s: 0.083` (2 frames) off I2V clips to skip frame-0 exposure pops.
- **Token hygiene:** always reference previous generations via `library:{job_id}` (or `library:{job_id}#n`) rather than inlining base64. Numeric/bool tool args must be real JSON numbers/bools, not strings.
- **Spend &amp; rate limits:** optional `[limits]` spend caps return `error_type=spend_limit`. Paid generate/edit/extend is token-bucketed (`paid_rpm`, default 30/min): HTTP 429 + `error_type=rate_limit` + `Retry-After`. Polls, audio analysis, frame extraction, import, and craft are free.

## Agent Skills (Plug-and-Play Multi-File Field Manuals)

Rather than teaching your agent Imaginarium's workflows from scratch, three progressive-disclosure multi-file skills (8 validated files, compact enough for local 27B models on offline ApexOS nodes) ship under `.agents/skills/`:

- **[`imaginarium`](../.agents/skills/imaginarium/SKILL.md)** (+ [`models-and-params.md`](../.agents/skills/imaginarium/references/models-and-params.md), [`minimax-h3-and-self-hosted.md`](../.agents/skills/imaginarium/references/minimax-h3-and-self-hosted.md), [`blender-3d-and-v2v.md`](../.agents/skills/imaginarium/references/blender-3d-and-v2v.md)) — studio routing hub, 19-model/19-tool catalog, MiniMax H3 Lip-Sync &amp; `Ref2VA`, Vast.ai offline pre-flight batch protocol, and local `$0` Blender 5.2 V2V rules.
- **[`imaginarium-music-video`](../.agents/skills/imaginarium-music-video/SKILL.md)** (+ [`timeline-cookbook.md`](../.agents/skills/imaginarium-music-video/references/timeline-cookbook.md)) — end-to-end music-video pipeline: Sonus-RS compose, 3-Stage Hybrid Musical Engine (`lipsync_blocks`), Emotional Expression Reference Kit, hybrid H3 + Blender V2V + Grok rendering, contact-sheet QC, zero-drift `style.default_transition`, and Cloud vs. Vast.ai budget math.
- **[`imaginarium-short-film`](../.agents/skills/imaginarium-short-film/SKILL.md)** (+ [`short-film-cookbook.md`](../.agents/skills/imaginarium-short-film/references/short-film-cookbook.md)) — 5-mode storytelling pipeline including Talking / Lip-Synced Character Shorts, Narrated Transmissions, 2.5D/3D Blender Parallax, Surreal Latent-Space ("Good Slop"), and Ambient Foley Mini-Docs.

Install globally for Antigravity / Claude Code / Codex / Hermes across all workspaces:

```bash
mkdir -p ~/.agents/skills
ln -s /path/to/Imaginarium-RS/.agents/skills/imaginarium ~/.agents/skills/imaginarium
ln -s /path/to/Imaginarium-RS/.agents/skills/imaginarium-music-video ~/.agents/skills/imaginarium-music-video
ln -s /path/to/Imaginarium-RS/.agents/skills/imaginarium-short-film ~/.agents/skills/imaginarium-short-film
```

## Wire format

Newline-delimited JSON-RPC 2.0 over stdio, protocol `2024-11-05` (compatible with Antigravity CLI `server/discover` → `initialize` fallback, Hermes, Claude Code, and ApexOS `agentd`). Logs on **stderr** only.
