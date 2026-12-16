# Artist-Safe Open Video Stack & Visual Forge 5-Pass Bridge

> **100% zero-copyleft commercial license firewall (`--license-tier apache2 | indie-safe`)**: Run unrestricted Apache-2.0 **Wan 2.2 / Wan 2.1 VACE / Wan 2.2 Animate-2** and Indie-Safe **Lightricks LTX-2.5** (`<$10M/yr`, native 48 kHz A/V) over self-hosted `vLLM-Omni` (`:8813`) and the `:8817` `diffusers` sidecar with **$0 marginal API spend**.

---

## 1. LicenseTier Decision Tree (`imaginarium models --license-tier ...`)

| Need | Recommended Models | `LicenseTier` | Notes |
|---|---|---|---|
| **Unrestricted global / EU commercial client work** | `wan22-ti2v-5b`, `wan22-t2v-a14b`, `wan22-i2v-a14b`, `wan-vace-14b`, `wan-animate-2` | **`apache2`** | Pure Apache 2.0 — zero geo exclusions, zero revenue cap, zero attribution strings |
| **Fast native 48 kHz A/V indie production (<$10M/yr)** | `ltx-2.5` (`ltx25`) | **`indie_safe`** | LTX-2.x Community License (free <$10M/yr, no EU ban; gated HF repo `--exclude "transformer_full/*"` = 72 GB) |
| **Attributed / internal MiniMax H3 work** | `minimax-h3-omni` (`h3-omni`) | **`custom_restricted`** | MiniMax Community License ($20M/yr cap, attribution, territory clauses) |
| **Zero-GPU instant cloud APIs** | `1.5`, `1.5-lite`, `omni`, `nb3`, `lyria-4` | **`commercial_api`** | Paid provider ToS |

---

## 2. Exact Frame Cadence, Canvas Grid & Wire Defaults (Auto-Enforced in Rust)

| Model ID (Aliases) | Frame Cadence | Canvas Grid | Audio | Key Defaults |
|---|---|---|---|---|
| `wan22-ti2v-5b` (`wan22-5b`) | `4k + 1` (`81`, `121`) | **16 px** (`1248×704` / `704×1248` @ 720p, `848×480` @ 480p) | Silent | `flow_shift=5.0` (720p) / `12.0` (480p), `guidance_scale=4.5`; ~21 GiB loaded / ~30 GiB peak BF16 |
| `wan22-t2v-a14b` / `wan22-i2v-a14b` | `4k + 1` | **16 px** | Silent | 28B/14B MoE (`boundary_ratio=0.875`), `guidance_scale=4.5` |
| `wan-vace-14b` (`vace`, `wan-vace`) | `4k + 1` | **16 px** | Silent | **Apache-2.0 Visual Forge 5-Pass Bridge target** (`Wan22VACEPipeline`) |
| `ltx-2.5` (`ltx25`, `ltx`) | **`8k + 1`** *(omit `duration` for dynamic `duration_head`!)* | **32 px** 1-stage (`960×544`, 8 steps) / **64 px** 2-stage (`1920×1088`, 8+3 steps) | **48 kHz stereo** | `CFG=1.0`; passing `image` auto-selects I2V |
| `wan-animate-2` (`animate2`) | `4k + 1` | **16 px** | Silent | `:8817` sidecar (`scripts/wan_animate2_server.py`), 10-step distilled `CFG=1.0` |
| `minimax-h3-omni` (`h3-omni`) | `17k + 5` (`4–15s`) | **32 px** (`1344×768`, `1536×672`) | **32 kHz stereo** | Optional `MiniMax-H3-Fun-Controlnet-Union` (dedicated ControlNet server startup!) |

---

## 3. Visual Forge Mk2 5-Pass Bridge (`ControlConditioning`)

Visual Forge Mk2 emits 5 synchronized audio-reactive GPU passes (`beauty.mp4`, `beauty_alpha.webm`, `edges.mp4`, `depth.mp4`, `flow.mp4`). Pass them directly into `imaginarium_video_generate` or `imaginarium_video_edit` (`wan-vace-14b` or `minimax-h3-omni` ControlNet):

- `control_type`: `"edges"` | `"depth"` | `"flow"` | `"canny"` | `"pose"` | `"inpaint"`
- `control_reference`: `library:{edges_or_depth_job_id}` — Rust `visual_bridge` **automatically downsamples 60 fps → 24 fps with nearest-neighbor scaling** on `edges`/`depth`/`inpaint` so crisp Sobel contours never smear!
- `source_reference`: optional `library:{beauty_job_id}` for V2V restyle/inpaint
- `mask_reference`: optional static PNG or `library:{beauty_alpha_job_id}` — Rust **automatically extracts an opaque binary luminance mask MP4** from VP9 `beauty_alpha.webm`!
- `control_context_scale`: conditioning strength (`0.0..2.0`, default `1.0`)

**100% Local + Apache-2.0 End-to-End Music Video Pipeline:**
`Audio Forge Mk1.2` → `imaginarium_analyze_audio` → `Visual Forge Mk2 (extra_passes: ["beauty_alpha", "edges", "depth"])` → `wan-vace-14b` (`control_type: "edges"`, `control_reference: "library:..."`) → `craft_video` (`beauty_alpha` overlay + EBU R128).

---

## 4. Prompting Rules by Model Family

- **`wan-animate-2` (STRICT Decoupled Objective Format — Linted in Rust!):** Never put motion or camera verbs in the prompt — let the `driving_video` (`reference_videos[0]`) own all choreography:
  ```text
  Character appearance description: [exact face, hair, outfit, footwear — ZERO motion verbs or emotions].
  Background description: [lighting, color palette, environment architecture — ZERO camera verbs].
  ```
- **`ltx-2.5`:** Single vivid paragraph describing both visual motion and synchronized diegetic audio/foley (48 kHz stereo); omit `duration` to let `duration_head` choose natural pacing.
- **Launchers:** Use `scripts/vast_open_video.sh <wan22-ti2v-5b|wan22-t2v-a14b|wan22-i2v-a14b|wan-vace-14b|ltx25-1stage|ltx25-2stage> start` (`:8813`) and `scripts/wan_animate2_server.py` (`:8817`).
