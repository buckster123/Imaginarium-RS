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
- **`minimax-h3-omni` Beat-Pinned `timeline_guides`:** Attach `timeline_guides: [{frame_index, upload_index}, ...]` (up to 8 entries / 16 uploads, CLI `--timeline-guide 48:1`) to pin Audio Forge downbeat keyframes at lossless quality inside one `FastH3-Omni` pass.

---

## 5. Multi-Model Single-Rig Hot-Swap Playbook (1 Big Disk, Zero Rig Churn!)

Rent **one** Vast.ai GPU node (96 GB Blackwell or 48–80 GB card) with a **350–500 GB NVMe disk**, pre-stage multiple models once, and hot-swap active models on `:8813` in ~20 seconds with **zero re-downloads** and **zero `imaginarium serve` restarts** (`MinimaxOmniClient` auto-discovers `/v1/models` on a 2-second TTL!):

```bash
# 1. Pre-download all models onto /data/models once:
./scripts/vast_open_video.sh prefetch wan22-ti2v-5b wan-vace-14b ltx25-1stage

# 2. Boot Visual Forge 5-Pass Bridge target first:
./scripts/vast_open_video.sh start wan-vace-14b

# 3. Hot-swap to LTX-2.5 (48 kHz native A/V) mid-session (~20s, zero re-download!):
./scripts/vast_open_video.sh switch ltx25-1stage

# 4. Inspect cached disk models + active :8813 server:
./scripts/vast_open_video.sh list
```

- **Dedicated Multi-GPU Recipe (`h3-regen-2k`, `CustomRestricted`):** `Efficient-Large-Model/Open-H3-Regenerate-2K` (`1344×768 → 2560×1440` 3-step latent refiner) requires **2× H200 (141 GB each, SP2)** and carries mixed upstream adapter licenses — only launch when intentionally using a 2× H200 node.
- **Browser Studio UI:** `VideoStudio.vue` includes a 1-click **`LicenseTier` filter bar** (`All | Apache 2.0 | Indie-Safe | Custom | Cloud`), the **Visual Forge 5-Pass ControlBridge** panel (`wan-vace-14b` / `h3-omni`), and the **`wan-animate-2`** decoupled prompt template button.
- **Sidecar Launcher:** Run `scripts/wan_animate2_server.py` on `:8817` alongside `:8813` when pairing dance transfer with `vLLM-Omni`.
