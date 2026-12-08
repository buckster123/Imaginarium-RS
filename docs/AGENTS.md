# Agent integration

## Antigravity CLI / Claude Code / Cursor MCP JSON

Local node (holds `XAI_API_KEY` and/or `GEMINI_API_KEY`):

```json
{
  "mcpServers": {
    "imaginarium": {
      "command": "/path/to/imaginarium",
      "args": ["mcp"],
      "env": {
        "XAI_API_KEY": "...",
        "GEMINI_API_KEY": "..."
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

## Tools (14)

| Tool | Purpose |
|---|---|
| `imaginarium_models` | 10-model capability matrix (xAI + Google) + live provider credential status |
| `imaginarium_estimate` | rough USD before spend (`kind=image\|video`, resolution-aware) |
| `imaginarium_image_generate` | T2I (`image` / `2.0` / `nano-banana` / `nb-lite` / `nb-pro`; `1k`/`1.5k`/`2k`/`4k`; `21:9` &amp; `5:2`) |
| `imaginarium_image_edit` | multi-reference image edit (up to 14 on Google Nano Banana, 5 on xAI 2.0, 3 on xAI 1.x; prefer `library:{job_id}`) |
| `imaginarium_video_generate` | T2V / I2V / R2V / pinned frames — `1.5` (default; `last_frame`, up to 4 `keyframes`, 14 `reference_images`, 3 preset voices, all combinable), `1.5-lite` (budget T2V/I2V), `omni` (Google Gemini Omni 1.2 Flash), or legacy `video` |
| `imaginarium_video_edit` | video edit (`video` or Google `omni`) |
| `imaginarium_video_extend` | extend clip (`video` 2–10s or Google `omni` 3–10s) |
| `imaginarium_import_media` | import local MP3/WAV/PNG/JPEG/WebP/MP4 (or base64/data-URL, max 40 MB) into `library:{job_id}` |
| `imaginarium_analyze_audio` | pure-Rust + `ffmpeg` BPM, 4/4 downbeats, RMS energy curve, sections, and beat-locked 1–15s `suggested_shots` with Video 1.5-valid `recommended_keyframe_timestamps_s` (free) |
| `imaginarium_extract_frame` | extract lossless PNG (`last` / `first` / `timestamp_s`) into `library:{job_id}` for zero-drift shot chaining (free) |
| `imaginarium_craft_video` | local `ffmpeg` assembly up to 96 clips, `music` bed, `transition: {kind, dur_s}` (`cut`, `dip_black`, `flash_white`, allowlisted `xfade`), and two-pass EBU R128 `loudnorm` (free) |
| `imaginarium_job_status` | one-shot poll (HTTP GET also polls pending video) |
| `imaginarium_job_wait` | block until done (`ping` / `tools/list` stay live) |
| `imaginarium_jobs_list` | recent local jobs (capped at 100) |

### Agent Tips
- **Long video:** prefer `no_wait=true` + `imaginarium_job_status` / `imaginarium_job_wait` when running multiple shots in parallel.
- **Music-video workflow:** `imaginarium_import_media` (master MP3) → `imaginarium_analyze_audio` → generate 3–4 visual-bible plates (`2.0` or `nano-banana`) → composite scene plates with `imaginarium_image_edit` → render hero shots on `1.5` (`image` + `reference_images`) and macro/atmosphere shots on `1.5-lite`, chaining continuous shots via `imaginarium_extract_frame(position="last")` → assemble in `imaginarium_craft_video` with clip `gain_db: -100` (silencing AI clip audio so only the master MP3 plays) and `style.loudnorm: true`. Trim `in_s: 0.083` (2 frames) off I2V clips to skip frame-0 exposure pops.
- **Token hygiene:** always reference previous generations via `library:{job_id}` (or `library:{job_id}#n`) rather than inlining base64. Numeric/bool tool args must be real JSON numbers/bools, not strings.
- **Spend &amp; rate limits:** optional `[limits]` spend caps return `error_type=spend_limit`. Paid generate/edit/extend is token-bucketed (`paid_rpm`, default 30/min): HTTP 429 + `error_type=rate_limit` + `Retry-After`. Polls, audio analysis, frame extraction, import, and craft are free.

## Agent Skills (Plug-and-Play Runbooks)

Rather than teaching your agent Imaginarium's workflows from scratch, two progressive-disclosure skills ship in the repository under `.agents/skills/`:

- **[`imaginarium`](../.agents/skills/imaginarium/SKILL.md)** (+ [`references/models-and-params.md`](../.agents/skills/imaginarium/references/models-and-params.md)) — general image/video generation, multi-provider selection (xAI + Google Gemini), `library:{job_id}` chaining, Video 1.5 keyframes/voices, and local `craft_video` assembly.
- **[`imaginarium-music-video`](../.agents/skills/imaginarium-music-video/SKILL.md)** (+ [`references/timeline-cookbook.md`](../.agents/skills/imaginarium-music-video/references/timeline-cookbook.md)) — end-to-end autonomous music-video production: optional track creation via Sonus-RS MCP (or BYO audio), beat/section analysis, visual bible & shot plates, hybrid `1.5` + `1.5-lite` budgeting, contact-sheet visual QC, beat-locked mastering, and `ffprobe` stream checks.

Install globally for Antigravity / Claude Code / Codex / Hermes across all workspaces:

```bash
mkdir -p ~/.agents/skills
ln -s /path/to/Imaginarium-RS/.agents/skills/imaginarium ~/.agents/skills/imaginarium
ln -s /path/to/Imaginarium-RS/.agents/skills/imaginarium-music-video ~/.agents/skills/imaginarium-music-video
```

## Wire format

Newline-delimited JSON-RPC 2.0 over stdio, protocol `2024-11-05` (compatible with Antigravity CLI `server/discover` → `initialize` fallback, Hermes, Claude Code, and ApexOS `agentd`). Logs on **stderr** only.
