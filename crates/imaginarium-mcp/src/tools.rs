//! MCP tool schemas.

use serde_json::{json, Value};

pub fn all_tool_schemas() -> Vec<Value> {
    vec![
        tool(
            "imaginarium_models",
            "List available media models across providers (xAI, Google Gemini/Lyria 4, Apache-2.0 Wan2.2/Wan-VACE/Wan-Animate-2, Indie-Safe LTX-2.5, MiniMax H3, Open Audio), license_tier firewall tags, capabilities, and live credential status.",
            json!({
                "type": "object",
                "properties": {
                    "license_tier": {
                        "type": "string",
                        "enum": ["apache2", "indie-safe", "custom-restricted", "commercial-api", "all"],
                        "description": "Optional commercial license firewall filter (apache2 = unrestricted Apache-2.0/MIT only; indie-safe = Apache-2.0 + indie-safe community models)"
                    }
                }
            }),
        ),
        tool(
            "imaginarium_estimate",
            "Estimate approximate USD cost before spending across image, video, music, sfx, or speech models ($0 free preflight).",
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["image", "video", "music", "sfx", "speech", "audio"] },
                    "model": { "type": "string", "description": "Model id or alias (xAI: image, quality, 2.0, video, 1.5, 1.5-lite, grok-tts · Google: nb3, nb-2.1, nb-lite, nb-pro, omni, lyria-4, gemini-tts · fal.ai/Open: h3-max, h3-lipsync, h3-turbo, h3-omni, wan-vace-14b, ltx-2.5, music3, acestep-xl, sa3-sfx, local-tts)" },
                    "n": { "type": "integer", "description": "Batch count (images/tracks/clips)" },
                    "duration": { "type": "integer", "description": "Duration in seconds (video/music/sfx)" },
                    "chars": { "type": "integer", "description": "Character count for speech/TTS estimation (default 500)" },
                    "resolution": { "type": "string", "enum": ["1k", "1.5k", "2k", "4k", "8k", "360p", "480p", "720p", "768p", "1080p"], "description": "Image (1k/2k/4k/8k) or Video (360p..4k; video omitted -> 720p)." }
                },
                "required": ["kind"]
            }),
        ),
        tool(
            "imaginarium_image_generate",
            "Text-to-image (or stateful Google multi-turn refinement via continue_job) via xAI Grok Imagine or Google Gemini Nano Banana 3 (nb3 / nano-banana, nb-2.1, nb-lite, nb-pro). Nano Banana 3 supports 1k/2k/4k/8k, ultra-wide 1:4–8:1 & 21:9, background='transparent' (RGBA PNG), thinking_level (minimal|medium|high), google_search grounding, and continue_job multi-turn refinement.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "model": { "type": "string", "description": "xAI: image | quality | 2.0 · Google: nb3 / nano-banana (Nano Banana 3) | nb-2.1 | nb-lite | nb-pro | full model id" },
                    "n": { "type": "integer", "default": 1 },
                    "aspect_ratio": { "type": "string", "description": "e.g. 16:9, 9:16, 1:1, 21:9, 5:2, 1:4, 4:1, 1:8, 8:1, auto" },
                    "resolution": { "type": "string", "enum": ["1k", "1.5k", "2k", "4k", "8k"] },
                    "quality": { "type": "string", "enum": ["low", "medium"], "description": "Image 2.0 only; omit for upstream default medium" },
                    "background": { "type": "string", "enum": ["auto", "transparent"], "description": "Nano Banana 3 only: 'transparent' returns 4-channel RGBA PNG" },
                    "thinking_level": { "type": "string", "enum": ["minimal", "medium", "high"], "description": "Nano Banana 3 only: reasoning effort before rendering" },
                    "google_search": { "type": "boolean", "default": false, "description": "Enable Grounding with Google Search (Nano Banana 3 / 2.1 / Pro; cannot combine with output_format='svg')" },
                    "continue_job": { "type": "string", "description": "Google multi-turn continuation: prior Imaginarium job_id (or raw Google interaction id) to refine statefully without re-uploading (single-turn only when output_format='svg')" },
                    "output_format": { "type": "string", "enum": ["png", "svg"], "default": "png", "description": "Nano Banana 3 only: 'svg' invokes svg_layering to return editable image/svg+xml with live text" }
                },
                "required": ["prompt"]
            }),
        ),
        tool(
            "imaginarium_image_edit",
            "Edit 1–14 source images (up to 14 on Google Nano Banana 3/2.1/Pro, up to 5 on xAI Image 2.0, up to 3 on xAI 1.x) with a text prompt. images: library:{job_id} refs (chain a previous generation — preferred, never expires), URLs, data: URLs, or file_ids. library:{job_id}#2 addresses the n-th image of a batch. Nano Banana 3 also supports hard binary PNG mask editing (mask=), background='transparent', output_format='svg', thinking_level, google_search, continue_job, and up to 8k resolution.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "images": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 14 },
                    "mask": { "type": "string", "description": "Nano Banana 3 only: lossless binary PNG mask (white >127 = edit, black <=127 = preserve) matching images[0] dimensions. Accepts library:{job_id}, data: URL, or URL." },
                    "model": { "type": "string", "description": "xAI: image | 2.0 · Google: nb3 / nano-banana | nb-2.1 | nb-lite | nb-pro" },
                    "n": { "type": "integer", "default": 1 },
                    "aspect_ratio": { "type": "string", "description": "e.g. 16:9, 9:16, 1:1, 21:9, 5:2, 1:4, 4:1, 1:8, 8:1, auto" },
                    "resolution": { "type": "string", "enum": ["1k", "1.5k", "2k", "4k", "8k"] },
                    "quality": { "type": "string", "enum": ["low", "medium"], "description": "Image 2.0 only; omit for upstream default medium" },
                    "background": { "type": "string", "enum": ["auto", "transparent"], "description": "Nano Banana 3 only: 'transparent' returns 4-channel RGBA PNG" },
                    "thinking_level": { "type": "string", "enum": ["minimal", "medium", "high"], "description": "Nano Banana 3 only" },
                    "google_search": { "type": "boolean", "default": false, "description": "Enable Grounding with Google Search (Nano Banana 3 / 2.1 / Pro)" },
                    "continue_job": { "type": "string", "description": "Google multi-turn continuation: prior Imaginarium job_id (or raw Google interaction id)" },
                    "output_format": { "type": "string", "enum": ["png", "svg"], "default": "png", "description": "Nano Banana 3 only: 'svg' invokes svg_layering (single-turn, no google_search)" }
                },
                "required": ["prompt", "images"]
            }),
        ),
        tool(
            "imaginarium_image_decompose",
            "Split a flat image into 3–6 full-canvas registered PNG layers via Google Nano Banana 3 (layer_decomposition). Layer 0 (library:{job_id}#0) is the cleanly inpainted opaque background; Layers 1..N (#1..#N) are isolated transparent RGBA cutouts (subjects, objects, text). Billed per returned layer.",
            json!({
                "type": "object",
                "properties": {
                    "image": { "type": "string", "description": "Source flat image: library:{job_id}, data: URL, URL, or file_id" },
                    "prompt": { "type": "string", "description": "Optional decomposition instructions" },
                    "model": { "type": "string", "default": "gemini-nano-banana-3", "description": "Defaults to gemini-nano-banana-3 (nb3)" },
                    "resolution": { "type": "string", "enum": ["1k", "2k", "4k"], "description": "Optional target layer resolution" },
                    "thinking_level": { "type": "string", "enum": ["minimal", "medium", "high"], "default": "high" }
                },
                "required": ["image"]
            }),
        ),
        tool(
            "imaginarium_image_upscale",
            "Directly upscale an existing image to 2K, 4K, or 8K via Google Nano Banana 3 (task='upscale') while preserving composition and aspect ratio. Best practice for 8K from 1K: upscale to 2K first, then 8K.",
            json!({
                "type": "object",
                "properties": {
                    "image": { "type": "string", "description": "Source image: library:{job_id}, data: URL, URL, or file_id" },
                    "resolution": { "type": "string", "enum": ["2k", "4k", "8k"], "default": "4k", "description": "Target resolution (2k, 4k, or 8k)" },
                    "model": { "type": "string", "default": "gemini-nano-banana-3" },
                    "gcs_uri": { "type": "string", "description": "Optional gs://... bucket URI for Vertex Enterprise 8K URI delivery" }
                },
                "required": ["image"]
            }),
        ),
        tool(
            "imaginarium_video_generate",
            "Generate video via xAI grok-imagine-video-1.5 (default), 1.5-lite, legacy video, Google gemini-omni-1.2-flash ('omni'), OR MiniMax H3: minimax-h3-max ('h3-max', fal.ai T2VA/I2VA/Ref2VA), minimax-h3-lipsync ('h3-lipsync', fal.ai portrait + 5s–15m audio lip-sync), minimax-h3-turbo ('h3-turbo'), and minimax-h3-omni ('h3' / 'h3-omni', self-hosted zero-ComfyUI vLLM-Omni at 127.0.0.1:8813). MiniMax H3 supports up to 9 reference_images, 3 reference_videos (motion/style transfer — e.g. Blender guides!), and 3 reference_audios (library:{job_id} TTS/Sonus stems!) with native 32 kHz stereo audio & lip-sync. Prompt tags normalize <IMAGE_N>/@ImageN -> <Picture N>, <VIDEO_N> -> <Video N>, <AUDIO_N> -> <Audio N>. Defaults wait until done; set no_wait=true then job_status/job_wait.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "Optional when image, last_frame, keyframes, or minimax-h3-lipsync is set; required for T2V/Ref2VA." },
                    "image": { "type": "string", "description": "First frame pin / I2V start frame / portrait for minimax-h3-lipsync: library:{job_id}, URL, data: URL, or file_id" },
                    "last_frame": { "type": "string", "description": "Closing frame pin (Video 1.5, Google Omni, MiniMax H3): library:{job_id}, URL, data: URL, or file_id." },
                    "keyframes": {
                        "type": "array",
                        "maxItems": 4,
                        "description": "Mid-video keyframe anchors (Video 1.5 max 4; MiniMax H3 Max max 1 middle frame).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "image": { "type": "string", "description": "library:{job_id}, URL, data: URL, or file_id" },
                                "timestamp_s": { "type": "number", "description": "Anchor time in seconds strictly inside (0, duration)" }
                            },
                            "required": ["image", "timestamp_s"]
                        }
                    },
                    "reference_images": { "type": "array", "items": { "type": "string" }, "maxItems": 14, "description": "Up to 14 on Video 1.5, 9 on MiniMax H3, 6 on Google Omni, 7 on legacy video." },
                    "reference_videos": { "type": "array", "items": { "type": "string" }, "maxItems": 3, "description": "MiniMax H3 Ref2VA reference videos (up to 3, library:{job_id} or URL — e.g. Blender motion guides or prior clips). Tag as <Video 1>…" },
                    "reference_audios": { "type": "array", "items": { "type": "string" }, "maxItems": 3, "description": "Video 1.5 preset voice_ids (eve, ara, leo, …) OR MiniMax H3 / Lip-Sync audio clips (library:{job_id}, URL, data: URL). Tag <Audio 1>… on H3." },
                    "voice_id": { "type": "string", "description": "Shorthand for a single reference_audios entry" },
                    "model": { "type": "string", "description": "xAI: 1.5 (default) | 1.5-lite | video · Google: omni · Apache-2.0 Open Video: wan22-ti2v-5b | wan22-t2v-a14b | wan22-i2v-a14b | wan-vace-14b (Visual Forge 5-pass bridge) | wan-animate-2 (:8817 dance transfer) · Indie-Safe (<$10M/yr): ltx-2.5 (48kHz A/V) · MiniMax H3: h3-omni | h3-max | h3-lipsync | h3-turbo" },
                    "duration": { "type": "integer", "minimum": 1, "maximum": 900, "description": "Seconds: 1–15s on xAI/Omni, 2–10s on Wan2.2/VACE (4k+1 frames), 2–15s on LTX-2.5 (8k+1 frames; omit for dynamic duration_head), 4–15s on h3-omni, 5–900s on h3-lipsync." },
                    "aspect_ratio": { "type": "string", "description": "1:1, 16:9, 9:16, 4:3, 3:4, 3:2, 2:3, 21:9, 5:2" },
                    "resolution": { "type": "string", "enum": ["360p", "480p", "720p", "768p", "1080p", "2k", "4k"] },
                    "seed": { "type": "integer", "minimum": 0, "description": "Optional reproducible random seed (open video & MiniMax H3 models)." },
                    "enable_transcription": { "type": "boolean", "default": true, "description": "Enable transcription alignment guidance on minimax-h3-lipsync." },
                    "control_type": { "type": "string", "enum": ["canny", "edges", "depth", "flow", "pose", "inpaint"], "description": "Visual Forge Mk2 5-pass ControlBridge conditioning modality (wan-vace-14b Apache-2.0 or minimax-h3-omni ControlNet Union)." },
                    "control_reference": { "type": "string", "description": "library:{job_id} or URL pointing to a Visual Forge Mk2 pass (edges/depth/flow) or Blender guide (auto-resampled cleanly to 24 fps)." },
                    "source_reference": { "type": "string", "description": "Optional source video (e.g. Visual Forge beauty.mp4) for V2V restyle/inpaint." },
                    "mask_reference": { "type": "string", "description": "Optional static PNG or Visual Forge beauty_alpha.webm temporal mask (auto-converted to binary luma mask MP4)." },
                    "control_context_scale": { "type": "number", "minimum": 0.0, "maximum": 2.0, "default": 1.0, "description": "Control conditioning strength (default 1.0)." },
                    "timeline_guides": {
                        "type": "array",
                        "maxItems": 8,
                        "description": "Optional beat-pinned or signed-tail keyframe/clip/audio anchors for self-hosted vLLM-Omni Base MiniMax H3 (quality='lossless', up to 8 entries / 16 guide_files uploads; negative frame_index like -22 anchors from window tail).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "frame_index": { "type": "integer", "description": "Signed 24 fps target frame index (0 = opening, 36 = frame 36, -22 = 22 frames before end)" },
                                "upload_index": { "type": "integer", "minimum": 0, "maximum": 15, "description": "Legacy shorthand for image.upload_index (0..15)" },
                                "image": {
                                    "type": "object",
                                    "properties": {
                                        "upload_index": { "type": "integer", "minimum": 0, "maximum": 15 },
                                        "source_frame": { "type": "integer", "minimum": 0 }
                                    },
                                    "required": ["upload_index"]
                                },
                                "video": {
                                    "type": "object",
                                    "properties": {
                                        "upload_index": { "type": "integer", "minimum": 0, "maximum": 15 },
                                        "start_frame": { "type": "integer", "minimum": 0 },
                                        "num_frames": { "type": "integer", "minimum": 1 }
                                    },
                                    "required": ["upload_index"]
                                },
                                "audio": {
                                    "type": "object",
                                    "properties": {
                                        "upload_index": { "type": "integer", "minimum": 0, "maximum": 15 },
                                        "start_s": { "type": "number", "minimum": 0.0 },
                                        "duration_s": { "type": "number", "minimum": 0.0 }
                                    },
                                    "required": ["upload_index"]
                                }
                            },
                            "required": ["frame_index"]
                        }
                    },
                    "guide_files": {
                        "type": "array",
                        "maxItems": 16,
                        "items": { "type": "string" },
                        "description": "Dedicated vLLM-Omni guide_files uploads (library:{job_id} or URL) referenced by timeline_guides upload_index."
                    },
                    "loras": {
                        "type": "array",
                        "maxItems": 8,
                        "description": "Request-time dynamic LoRA stack for vLLM-Omni MiniMax H3 (confined leaf .safetensors filenames in {IMAGINARIUM_HOME}/loras/).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "filename": { "type": "string" },
                                "scale": { "type": "number", "default": 1.0 }
                            },
                            "required": ["name", "filename"]
                        }
                    },
                    "continue_from": { "type": "string", "description": "Continue seamlessly from a prior vLLM-Omni H3 job (library:{job_id}, job_id, or upstream video_id; 22-frame latent tail carry)." },
                    "continue_overlap_frames": { "type": "integer", "minimum": 5, "description": "vLLM-Omni continuation overlap frames (5 + 17k, default 22)." },
                    "audio_mode": { "type": "string", "enum": ["auto", "lock_source"], "description": "vLLM-Omni H3 audio mode ('lock_source' locks uploaded soundtrack latent at clean timestep 1.0)." },
                    "sigma_preset": { "type": "string", "enum": ["t2v_max_surreal_6", "t2v_balanced_7", "t2v_safest_8", "i2v_surreal_7", "i2v_safe_surreal_8"], "description": "Curated H3 sigma / flow_shift preset for vLLM-Omni." },
                    "flow_shift": { "type": "number", "description": "Optional vLLM-Omni video flow_shift override." },
                    "audio_flow_shift": { "type": "number", "description": "Optional vLLM-Omni audio_flow_shift override." },
                    "num_inference_steps": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Optional vLLM-Omni inference step override." },
                    "sampler": { "type": "string", "enum": ["euler", "res_multistep", "heun"], "description": "Optional vLLM-Omni ODE solver." },
                    "no_wait": { "type": "boolean", "default": false }
                }
            }),
        ),
        tool(
            "imaginarium_video_edit",
            "Edit/restyle an existing video with a text prompt (xAI legacy 'video' <=8.4s OR Apache-2.0 'wan-vace-14b' with optional Visual Forge 5-pass control_type/control_reference/mask_reference). video: library:{job_id} (preferred), URL, data: URL, or file_id.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "video": { "type": "string" },
                    "model": { "type": "string", "description": "video (xAI legacy <=8.4s, default) or wan-vace-14b (Apache-2.0 Visual Forge V2V bridge)" },
                    "control_type": { "type": "string", "enum": ["canny", "edges", "depth", "flow", "pose", "inpaint"] },
                    "control_reference": { "type": "string" },
                    "mask_reference": { "type": "string" },
                    "control_context_scale": { "type": "number", "minimum": 0.0, "maximum": 2.0 },
                    "no_wait": { "type": "boolean", "default": false }
                },
                "required": ["prompt", "video"]
            }),
        ),
        tool(
            "imaginarium_video_extend",
            "Extend video from last frame. video: library:{job_id} (chain a previous video — preferred), URL, or file_id. duration is extension segment only (2–10s, default 6). Values outside that range are rejected, not clamped.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "video": { "type": "string" },
                    "duration": { "type": "integer", "minimum": 2, "maximum": 10 },
                    "model": { "type": "string" },
                    "no_wait": { "type": "boolean", "default": false }
                },
                "required": ["prompt", "video"]
            }),
        ),
        tool(
            "imaginarium_craft_video",
            "Cut finished library jobs into ONE edited video on the node (free, ffmpeg — no upstream spend). \
             timeline = VideoTimeline v1: {version:1, clips:[segments], overlays?, image_overlays?, music?, audio_tracks?, style?, fades?}. Up to 96 segments. Segment kinds: \
             {job_id, in_s?, out_s?, speed? 0.5-2, gain_db?, transition?} = video clip · {kind:'still', job_id, dur_s, zoom_to? 1-3, transition?} \
             = Ken-Burns image · {kind:'card', dur_s, card_color?, transition?} = title card. Optional transition (on segment index > 0): \
             {kind: 'cut'|'dip_black'|'flash_white'|'fade'|'dissolve'|'wipeleft'|'wiperight'|'smoothleft'|'smoothright'|'circleopen'|'zoomin'|..., dur_s?: 0.35}. \
             Every segment takes captions: [{text, start_s, end_s, x?, y?, bg_box?}] in SEGMENT-LOCAL seconds (x<0 auto-centers horizontally; y<0 anchors from bottom; bg_box:true adds translucent cinema subtitle pill). \
             image_overlays (up to 16, master clock): [{job_id, asset_index?, start_s?, end_s?, x?, y?, x_end?, y_end?, width?, height?, opacity?, fade_in_s?, fade_out_s?}] \
             composites transparent RGBA PNGs (e.g. Nano Banana 3 transparent logos or `decompose` parallax layers via job_id 'library:<id>#<n>' or asset_index) cleanly before the yuv420p clamp. \
             music: {job_id, in_s?, dur_s?, start_s?, gain_db?, fade_in_s?, fade_out_s?} and audio_tracks (up to 32 cues with identical shape) mix score beds, narrator VO cues (from imaginarium_speech_generate), and SFX on the master clock. \
             style: {letterbox_frac? 0-0.45, letterbox_reveal_s?, loudnorm?, card_bg?, caption_color?, default_transition?: {kind, dur_s}}. \
             Timeline-level video/audio_fade_in/out_s fade the whole piece. Default (wait=false) returns a \
             pending job immediately — poll imaginarium_job_status until done, then the result is a normal \
             library job (content/thumb routes, chainable). wait=true blocks until rendered.",
            json!({
                "type": "object",
                "properties": {
                    "timeline": { "type": "object", "description": "VideoTimeline v1 (see tool description)" },
                    "wait": { "type": "boolean", "default": false }
                },
                "required": ["timeline"]
            }),
        ),
        tool(
            "imaginarium_craft_blender",
            "Render a local 3D / procedural clip via optional headless Blender (free, $0 API spend — requires Blender 4.2+/5.2 LTS on PATH or config.blender.binary). Outputs normalized H.264 yuv420p MP4 straight into library:{job_id} so it chains directly into imaginarium_video_edit (V2V restyle of exact 3D choreography!) or imaginarium_craft_video. \
             Presets: \
             - parallax_3d: projects NB3 image decompose layers (source_job_id) onto real 3D Z-planes with a 35mm camera move (push_in|pull_back|arc_left|arc_right|crane_up|drift), optional dof_fstop, and 3D particles (none|embers|dust|snow). \
             - motion_guide: renders deterministic full-viewport 3D camera choreography (scenes: vortex_corridor|cathedral_orbit|monolith_rise|orbital_spheres|falling_shards|wave_horizon; styles: shaded|clay|wireframe|silhouette) with optional grounded 1.75m articulated humanoid subject_proxy, beat-synced choreo_motion (stage_sway_sing|groove_step|spin_360|walk_forward|walk_away_ots|dj_deck_groove|club_shuffle|liquid_arms|drop_headnod_deck|vinyl_cue_lean|crowd_hands_up|slow_trance_sway|shoulder_groove_turn driven by optional audio_job_id), key_light_azimuth_deg, lens_mm, safe_zone_21_9 framing, and export_passes: ['depth','normal'] for video_edit / MiniMax H3 Ref2VA. \
             - audio_reactive: drives 3D procedural visualizers (chladni_grid|copper_filaments|orbital_rings|obsidian_monolith|star_tunnel) from an analyzed library audio_job_id's downbeats & energy curves. \
             - emblem_3d: extrudes/embosses a transparent RGBA PNG or SVG (source_job_id) into metallic 3D geometry (brushed_copper|obsidian_glass|chrome|matte_gold) with sweeping tungsten rim light (camera_move: reveal_orbit|slow_push|tilt_rise).",
            json!({
                "type": "object",
                "properties": {
                    "preset": { "type": "string", "enum": ["parallax_3d", "motion_guide", "audio_reactive", "emblem_3d"] },
                    "source_job_id": { "type": "string", "description": "library:{job_id} for parallax_3d (NB3 decompose) or emblem_3d (transparent PNG/SVG)" },
                    "audio_job_id": { "type": "string", "description": "library:{job_id} audio track for audio_reactive or beat-synced motion_guide choreo_motion" },
                    "scene": { "type": "string", "description": "Scene name for motion_guide or audio_reactive" },
                    "camera_move": { "type": "string", "description": "Camera motion preset for parallax_3d or emblem_3d" },
                    "style": { "type": "string", "enum": ["shaded", "clay", "wireframe", "silhouette"], "description": "Shading style for motion_guide" },
                    "material": { "type": "string", "enum": ["brushed_copper", "obsidian_glass", "chrome", "matte_gold"], "description": "Material for emblem_3d" },
                    "palette": { "type": "string", "enum": ["obsidian_copper", "nordic_slate", "monochrome", "emerald_abyss", "solar_ember"] },
                    "bg_color": { "type": "string", "description": "Optional #RRGGBB background override" },
                    "accent_color": { "type": "string", "description": "Optional #RRGGBB accent override" },
                    "engine": { "type": "string", "enum": ["eevee", "workbench", "cycles"], "description": "Optional Blender engine override" },
                    "particles": { "type": "string", "enum": ["none", "embers", "dust", "snow"], "description": "3D particle motes for parallax_3d" },
                    "aspect_ratio": { "type": "string", "description": "21:9 (default), 16:9, 9:16, 1:1, 4:3, 5:2" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "fps": { "type": "integer", "default": 24, "minimum": 12, "maximum": 60 },
                    "dur_s": { "type": "number", "default": 6.0, "minimum": 0.25, "maximum": 30.0 },
                    "in_s": { "type": "number", "default": 0.0, "description": "Audio start offset for audio_reactive" },
                    "intensity": { "type": "number", "default": 1.0 },
                    "speed": { "type": "number", "default": 1.0 },
                    "depth_spread_m": { "type": "number", "default": 7.5 },
                    "dof_fstop": { "type": "number", "default": 0.0 },
                    "extrude_depth": { "type": "number", "default": 0.14 },
                    "seed": { "type": "integer", "default": 42 },
                    "samples": { "type": "integer", "default": 0 },
                    "export_passes": { "type": "array", "items": { "type": "string", "enum": ["beauty", "depth", "normal"] } },
                    "subject_proxy": { "type": "boolean", "default": false, "description": "Spawn a grounded 1.75m articulated clay/shaded humanoid mannequin at world origin (z=0) for motion_guide / MiniMax H3 Ref2VA" },
                    "choreo_motion": { "type": "string", "enum": ["stage_sway_sing", "groove_step", "spin_360", "walk_forward", "walk_away_ots", "dj_deck_groove", "club_shuffle", "liquid_arms", "drop_headnod_deck", "vinyl_cue_lean", "crowd_hands_up", "slow_trance_sway", "shoulder_groove_turn"], "description": "Beat-synced procedural choreography for motion_guide (implies subject_proxy=true; optionally supply audio_job_id + in_s for DSP downbeat lock)" },
                    "key_light_azimuth_deg": { "type": "number", "description": "Directional key-light azimuth in degrees for motion_guide (-45=camera-left, 45=camera-right, 0=frontal)" },
                    "lens_mm": { "type": "number", "minimum": 14.0, "maximum": 135.0, "description": "Camera focal length in mm for motion_guide (default 35.0)" },
                    "safe_zone_21_9": { "type": "boolean", "default": false, "description": "Frame subject_proxy inside the middle ~78% vertical band of 16:9 output for 1344x768 -> 1456x624 (21:9) center-crop safety" },
                    "note": { "type": "string" },
                    "wait": { "type": "boolean", "default": false }
                },
                "required": ["preset"]
            }),
        ),
        tool(
            "imaginarium_craft_svg",
            "Render an animated SVG or built-in vector motion-graphics preset locally via headless Chromium CDP + ffmpeg (free, $0 API spend, zero network access). Supports custom SMIL/CSS/@keyframes SVG XML, animating a Nano Banana 3 --svg library asset (source_job_id + inject_css/inject_script), or 4 built-in presets: lower_third (broadcast/VHS/noir/cyber_hud chyron), rubber_stamp (slamming ink stamp), terminal_type (retro phosphor CRT typing + progress bar), and kinetic_lyrics (timed cues from HME vocal_phrases). Set transparent=true to output VP9 yuva420p alpha WebM ready for craft_video image_overlays, or transparent=false for opaque H.264 MP4.",
            json!({
                "type": "object",
                "properties": {
                    "preset": { "type": "string", "enum": ["custom", "lower_third", "rubber_stamp", "terminal_type", "kinetic_lyrics"], "default": "custom" },
                    "svg_xml": { "type": "string", "description": "Raw <svg>...</svg> markup (preset=custom)" },
                    "source_job_id": { "type": "string", "description": "library:{job_id} SVG asset (e.g. from Nano Banana 3 --svg)" },
                    "inject_css": { "type": "string", "description": "Optional CSS (@keyframes/styles) injected into the SVG document" },
                    "inject_script": { "type": "string", "description": "Optional JS defining window.__setTime(t, dur) for deterministic animation" },
                    "title": { "type": "string", "description": "Primary text (lower_third, rubber_stamp, terminal_type header)" },
                    "subtitle": { "type": "string", "description": "Secondary line (lower_third, rubber_stamp)" },
                    "lines": { "type": "array", "items": { "type": "string" }, "description": "Lines typed sequentially (terminal_type)" },
                    "cues": { "type": "array", "items": { "type": "object", "properties": { "text": { "type": "string" }, "start_s": { "type": "number" }, "end_s": { "type": "number" } }, "required": ["text", "start_s", "end_s"] }, "description": "Timed lyric/title cues (kinetic_lyrics)" },
                    "theme": { "type": "string", "enum": ["noir", "vhs", "cyber_hud", "bureau"], "default": "noir" },
                    "accent_color": { "type": "string", "description": "Optional #RRGGBB accent color" },
                    "bg_color": { "type": "string", "description": "Optional #RRGGBB background color (ignored when transparent=true)" },
                    "progress_end": { "type": "integer", "minimum": 0, "maximum": 100, "description": "Target progress % for terminal_type bar (e.g. 99)" },
                    "dur_s": { "type": "number", "default": 4.0, "minimum": 0.25, "maximum": 30.0 },
                    "fps": { "type": "integer", "default": 24, "minimum": 12, "maximum": 60 },
                    "aspect_ratio": { "type": "string", "default": "16:9", "description": "21:9, 16:9, 4:3, 9:16, 1:1, 5:2" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "transparent": { "type": "boolean", "default": false, "description": "true -> VP9 yuva420p alpha WebM for craft_video image_overlays; false -> H.264 MP4" },
                    "note": { "type": "string" }
                }
            }),
        ),
        tool(
            "imaginarium_import_media",
            "Import a local file (MP3, WAV, PNG, JPEG, WebP, MP4; max 40 MB) or base64/data-URL into the Imaginarium media library. Returns a completed JobResult whose job_id can be referenced as library:{job_id} in video_generate (image, last_frame, keyframes, reference_images), analyze_audio, extract_frame, and craft_video (music/clips/stills).",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Local filesystem path to import (preferred for MP3/MP4/PNG files)" },
                    "data": { "type": "string", "description": "Alternative to path: data:<mime>;base64,... URL or raw base64" },
                    "filename": { "type": "string", "description": "Optional filename hint (e.g. song.mp3)" },
                    "note": { "type": "string", "description": "Optional human note stored on the library job" }
                }
            }),
        ),
        tool(
            "imaginarium_speech_generate",
            "Synthesize narration, dialogue, or voiceover audio into library:{job_id} (ready for craft_video audio_tracks). Models: gemini-3.8-flash-tts (alias gemini-tts/tts, default — 30 voices like Kore/Aoede/Zephyr/Leda + natural-language acting direction via style, ~$0.018/1k chars), gemini-3.8-flash-lite-tts (tts-lite), grok-tts (xAI /v1/tts — voices eve/ara/rex/sal/leo + custom clones + inline [pause]/[whisper]/[sigh] tags, $0.015/1k chars), or local-tts (free offline Kokoro/Pocket-TTS via IMAGINARIUM_LOCAL_TTS_URL).",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Spoken text (max 8000 chars). On grok-tts supports inline stage tags like [pause], [whisper], [sigh]." },
                    "model": { "type": "string", "description": "gemini-tts (default), gemini-tts-lite, grok-tts, or local-tts" },
                    "voice": { "type": "string", "description": "Voice persona (Google: Kore/Aoede/Zephyr/Leda/Despina/Charon/...; xAI: eve/ara/rex/sal/leo/custom; Local: af_sky/...)" },
                    "style": { "type": "string", "description": "Google Gemini TTS acting/delivery direction, e.g. 'Speak softly and mysteriously like a late-night indie radio host'" },
                    "language": { "type": "string", "description": "BCP-47 language code (xAI default: 'en')" },
                    "output_format": { "type": "string", "enum": ["wav", "mp3"], "description": "Output format (default wav)" }
                },
                "required": ["text"]
            }),
        ),
        tool(
            "imaginarium_music_generate",
            "Generate full-length vocal songs or instrumental scores straight into library:{job_id} (ready for imaginarium_analyze_audio, minimax-h3-omni, Visual Forge, and craft_video). Supports BOTH cloud Google Lyria 4 AND $0-API self-hosted open-weight models: lyria-4 (alias lyria/google-music — Google Gemini Interactions API via GEMINI_API_KEY, ~$0.10/track, 48 kHz stereo up to 5 min, upfront Song Plan, audio-to-music conditioning via reference_audio, stateful iterative stem/section edits via continue_job), minimax-music-3 (alias music3, default — SGLang-Omni :8814, 32 kHz stereo WAV up to 6 min, 3-tier Structured Captions + tagged lyrics), ace-music-v1-flash (alias ace-flash/acemusic, ACE Music https://acemusic.ai — :23765, 48 kHz lossless WAV/FLAC up to 10 min), acestep-1.5-xl / acestep-1.5 (alias acestep-xl/acestep, MIT — :8815, up to 10 min), stable-audio-3-medium / stable-audio-3-small-music (alias sa3-medium/sa3-small-music, :8816 — licensed-data scores up to 380s). Pass n=2..8 for parallel multi-take sweeps!",
            json!({
                "type": "object",
                "properties": {
                    "style": { "type": "string", "description": "Music style description or MiniMax-Music3 3-tier Structured Caption (### Global Metadata / ### Vocal Details / ### Arrangement)" },
                    "lyrics": { "type": "string", "description": "Optional structured lyrics with [Verse], [Chorus], [Bridge] tags on their own lines (never put lyrics on the same line as a [Tag] on Music3)" },
                    "model": { "type": "string", "description": "lyria-4 (Google Gemini API, ~$0.10/track), minimax-music-3 (default, self-hosted), ace-music-v1-flash (ACE Music, https://acemusic.ai), acestep-1.5-xl, acestep-1.5, stable-audio-3-medium, or stable-audio-3-small-music" },
                    "instrumental": { "type": "boolean", "default": false, "description": "Pure instrumental (maps to [inst] on ACE-Step)" },
                    "duration_s": { "type": "number", "minimum": 5.0, "maximum": 600.0, "description": "Target song length in seconds (Music3: 25 frames/s up to 360s; ACE-Step: up to 600s; SA3 medium: up to 380s)" },
                    "bpm": { "type": "integer", "minimum": 30, "maximum": 300, "description": "Optional explicit tempo in BPM (ACE-Step)" },
                    "key_scale": { "type": "string", "description": "Optional musical key/scale e.g. 'C Major', 'Am' (ACE-Step)" },
                    "time_signature": { "type": "string", "description": "Optional time signature e.g. '4/4', '3/4' (ACE-Step)" },
                    "vocal_language": { "type": "string", "description": "Language code e.g. 'en', 'ja', 'zh' (ACE-Step)" },
                    "n": { "type": "integer", "minimum": 1, "maximum": 8, "default": 1, "description": "Number of candidate takes to generate in parallel (deterministic seed + i sweep; saved as library:{job_id}#0..#N)" },
                    "seed": { "type": "integer", "description": "Optional reproducible base seed" },
                    "steps": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Optional DiT diffusion steps override (8 for turbo/post-trained)" },
                    "thinking": { "type": "boolean", "default": true, "description": "Enable ACE-Step 5Hz LM planner" },
                    "reference_audio": { "type": "string", "description": "Optional library:{job_id} or local path for covers, audio-to-music conditioning (Lyria 4 / Audio Forge seeds!), restyle, inpainting, or continuation" },
                    "continue_job": { "type": "string", "description": "Optional prior Imaginarium job ID (library:{job_id} or Google interaction ID) for stateful iterative stem/section editing on lyria-4 (previous_interaction_id)" },
                    "init_noise_level": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Audio-to-audio noise strength (Stable Audio 3)" },
                    "repaint_start_s": { "type": "number", "minimum": 0.0, "description": "Optional repaint/inpaint start in seconds" },
                    "repaint_end_s": { "type": "number", "minimum": 0.0, "description": "Optional repaint/inpaint end in seconds" },
                    "output_format": { "type": "string", "enum": ["wav", "mp3", "flac"], "description": "Preferred audio container (default wav)" }
                },
                "required": ["style"]
            }),
        ),
        tool(
            "imaginarium_sfx_generate",
            "Generate sound effects, foley, risers, impacts, and ambient beds via commercially open-weight Stable Audio 3.0 straight into library:{job_id} ($0 marginal API spend, trained on licensed Freesound/AudioSparx data; ready for craft_video audio_tracks). Models: stable-audio-3-small-sfx (alias sa3-sfx/sfx, default — 433M CPU-capable in ~2 GB RAM, 5s SFX in ~0.7s, up to 120s) or stable-audio-3-medium (alias sa3-medium — 1.4B GPU, up to 380s). Prefix prompts with 'TrackType: SFX, ' for highest semantic adherence.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "Detailed sonic description: core source + action/decay + mic/room character (prefix 'TrackType: SFX, ')" },
                    "negative_prompt": { "type": "string", "description": "Optional negative prompt (used on Stable Audio 3 -base checkpoints)" },
                    "model": { "type": "string", "description": "stable-audio-3-small-sfx (default) or stable-audio-3-medium" },
                    "duration_s": { "type": "number", "minimum": 1.0, "maximum": 380.0, "default": 5.0, "description": "Clip duration in seconds (1–120s small-sfx; 1–380s medium)" },
                    "steps": { "type": "integer", "minimum": 1, "maximum": 100, "default": 8, "description": "Sampling steps (8 for post-trained, 50 for -base)" },
                    "cfg_scale": { "type": "number", "minimum": 0.5, "maximum": 15.0, "default": 1.0, "description": "CFG scale (1.0 for post-trained, ~7.0 for -base)" },
                    "n": { "type": "integer", "minimum": 1, "maximum": 8, "default": 1, "description": "Number of candidate variations (saved as library:{job_id}#0..#N)" },
                    "seed": { "type": "integer", "description": "Optional reproducible base seed" },
                    "init_audio": { "type": "string", "description": "Optional library:{job_id} or local path for Audio-to-Audio or inpainting/continuation" },
                    "init_noise_level": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Audio-to-audio noise strength (0.0=preserve, 1.0=replace)" },
                    "inpaint_start_s": { "type": "number", "minimum": 0.0, "description": "Optional inpaint mask start in seconds" },
                    "inpaint_end_s": { "type": "number", "minimum": 0.0, "description": "Optional inpaint mask end in seconds" }
                },
                "required": ["prompt"]
            }),
        ),
        tool(
            "imaginarium_analyze_audio",
            "3-Stage Hybrid Musical Engine: Stage 1 analyzes an audio/video track offline in pure Rust + ffmpeg ($0) for BPM, downbeats, RMS energy, structural sections, 50ms stereo Center/Side vocal-pause valleys (`vocal_pauses`), and beat-locked `suggested_shots`. Set `semantic=true` (~$0.02–$0.05 via your existing Google API key, default `gemini-4-neon` or `gemini-3.8-flash`) to run Stage 2 (Gemini Native-Audio Musical Director with strict MM:SS.t timecodes) + Stage 3 fusion, returning `semantic` (key, timbre, emotional peaks, per-section & per-phrase vocal delivery + facial expression cues) and unbroken sentence-aligned `lipsync_blocks` snapped to verified breath/section pauses so MiniMax H3 Lip-Sync never cuts mid-sentence.",
            json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "library:{job_id}, bare job_id, or local file path (local MCP)" },
                    "min_shot_s": { "type": "number", "default": 5.0, "minimum": 1.0, "maximum": 15.0 },
                    "max_shot_s": { "type": "number", "default": 12.0, "minimum": 1.0, "maximum": 15.0 },
                    "include_beats": { "type": "boolean", "default": false, "description": "Include every individual beat timestamp (downbeats_s is always returned)" },
                    "semantic": { "type": "boolean", "default": false, "description": "Enable Stage-2 Gemini Native-Audio Musical Director + Stage-3 phrase-locked lipsync_blocks" },
                    "model": { "type": "string", "default": "gemini-4-neon", "description": "Gemini audio model when semantic=true: gemini-4-neon (default flagship), gemini-3.8-flash (fast ~$0.02), gemini-4-argon, gemini-3.1-pro-preview, gemini-2.5-flash" },
                    "lyrics": { "type": "string", "description": "Optional reference lyrics text for verbatim line alignment" },
                    "style_context": { "type": "string", "description": "Optional visual/transition aesthetic context (e.g. 'dark Nordic noir — prefer dip_black')" },
                    "lipsync_max_shot_s": { "type": "number", "default": 24.0, "minimum": 6.0, "maximum": 60.0, "description": "Max unbroken lip-sync block length in seconds (default 24s for full-stanza H3 takes)" }
                },
                "required": ["source"]
            }),
        ),
        tool(
            "imaginarium_slice_audio",
            "Slice an exact time window [start_s, start_s + duration_s] from an audio or video file via ffmpeg (free, sample-accurate WAV or MP3) and import it straight into the library as library:{job_id}. Ideal for feeding chorus vocal stems or dialogue lines into MiniMax H3 Lip-Sync / Ref2VA.",
            json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "library:{job_id}, bare job_id, or local file path (local MCP)" },
                    "start_s": { "type": "number", "minimum": 0.0, "description": "Start offset in seconds" },
                    "duration_s": { "type": "number", "minimum": 0.1, "maximum": 900.0, "description": "Slice duration in seconds" },
                    "format": { "type": "string", "enum": ["wav", "mp3"], "default": "wav" },
                    "note": { "type": "string", "description": "Optional note stored on the sliced audio job" }
                },
                "required": ["source", "start_s", "duration_s"]
            }),
        ),
        tool(
            "imaginarium_extract_frame",
            "Extract a lossless PNG frame (last, first, or exact timestamp_s) from a video via ffmpeg and import it into the library as a new library:{job_id} image job. Use this for zero-drift multi-shot chaining (extract shot N's last frame → pass as shot N+1's image + persistent reference_images).",
            json!({
                "type": "object",
                "properties": {
                    "video": { "type": "string", "description": "library:{job_id}, bare job_id, or local video path (local MCP)" },
                    "position": { "type": "string", "enum": ["last", "first", "timestamp"], "default": "last" },
                    "timestamp_s": { "type": "number", "minimum": 0.0, "description": "Seconds into the video (required when position=timestamp; implies timestamp mode if set)" },
                    "note": { "type": "string", "description": "Optional note stored on the extracted frame job" }
                },
                "required": ["video"]
            }),
        ),
        tool(
            "imaginarium_video_qa",
            "Run the 3-tier Video Quality & Motion Gate on a generated clip ($0.00 local Tier 0 pure-Rust optical-flow motion-guide matcher + temporal stability/freeze/jump detector; optional Tier 1 Vast.ai V-JEPA 2 GPU sidecar physics surprise when IMAGINARIUM_JEPA_URL is set; optional Tier 2 Gemini Flash 4-frame semantic judge when escalate_vlm is requested). Returns structured accept|retry|escalate_to_vlm verdict.",
            json!({
                "type": "object",
                "properties": {
                    "video": { "type": "string", "description": "Target clip: library:{job_id}, bare job_id, or local video path (local MCP)" },
                    "reference_video": { "type": "string", "description": "Optional reference clip (e.g. Blender motion_guide) for texture-invariant camera & spatial motion matching" },
                    "prompt": { "type": "string", "description": "Optional generation prompt (used only when Tier 2 VLM escalation runs)" },
                    "sample_frames": { "type": "integer", "minimum": 16, "maximum": 64, "default": 32, "description": "Frames sampled by Tier 1 V-JEPA 2 sidecar (16..=64)" },
                    "min_motion_similarity": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Override minimum motion_similarity when reference_video is provided" },
                    "min_stability_score": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Override minimum Tier 0 temporal stability_score" },
                    "min_physics_score": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Override minimum Tier 1 V-JEPA 2 physics_score" },
                    "escalate_vlm": { "type": "string", "description": "Optional Tier 2 Gemini VLM model (e.g. 'gemini-3.8-flash') for borderline/failed clips" },
                    "always_run_vlm": { "type": "boolean", "default": false, "description": "Force Tier 2 VLM check even when Tier 0/1 clearly pass" }
                },
                "required": ["video"]
            }),
        ),
        tool(
            "imaginarium_job_status",
            "One-shot status for a local job_id (polls upstream if pending).",
            json!({
                "type": "object",
                "properties": {
                    "job_id": { "type": "string" }
                },
                "required": ["job_id"]
            }),
        ),
        tool(
            "imaginarium_job_wait",
            "Block until job completes or poll timeout (config poll.timeout_s, default 600). Prefer for long video when client timeout allows.",
            json!({
                "type": "object",
                "properties": {
                    "job_id": { "type": "string" }
                },
                "required": ["job_id"]
            }),
        ),
        tool(
            "imaginarium_jobs_list",
            "List recent local jobs (id, status, mode, model).",
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 20, "minimum": 1, "maximum": 100, "description": "Capped at 100." }
                }
            }),
        ),
        tool(
            "imaginarium_review_create",
            "Publish a local LAN Screening Room batch (audio takes, videos, images, or markdown storyboards) so the user can audition/review from any device on the local subnet and send back selected winners + approve/revise/reject feedback.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Short title shown at top of the Screening Room batch" },
                    "question": { "type": "string", "description": "Optional prompt/question for the reviewer" },
                    "allow_multi_select": { "type": "boolean", "default": true, "description": "Allow picking multiple winning candidates (default true)" },
                    "items": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string", "description": "Optional candidate ID returned in selected_ids" },
                                "label": { "type": "string", "description": "Display label on the screening card" },
                                "subtitle": { "type": "string", "description": "Optional metadata line (e.g. '32 kHz · 3:00 · seed 200')" },
                                "group": { "type": "string", "description": "Optional section header to group A/B comparisons" },
                                "kind": { "type": "string", "enum": ["audio", "video", "image", "markdown", "text"] },
                                "source": { "type": "string", "description": "library:{job_id}, library:{job_id}#N, or absolute local file path" },
                                "inline_text": { "type": "string", "description": "Optional inline markdown/lyrics/text body" },
                                "notes": { "type": "string", "description": "Optional collapsible lyrics/prompt/notes drawer on a media card" }
                            },
                            "required": ["label"]
                        }
                    }
                },
                "required": ["title", "items"]
            }),
        ),
        tool(
            "imaginarium_review_wait",
            "Check or wait for a human Screening Room decision (approved/revise/rejected + selected_ids + saved_shader_ids + timestamped timeline_notes + optional note). Set no_wait=true for a one-shot status check.",
            json!({
                "type": "object",
                "properties": {
                    "review_id": { "type": "string" },
                    "timeout_s": { "type": "integer", "default": 300, "minimum": 1, "maximum": 7200 },
                    "no_wait": { "type": "boolean", "default": false }
                },
                "required": ["review_id"]
            }),
        ),
        tool(
            "imaginarium_forge_project",
            "Create, get, or list Audio Forge projects (deterministic 48 kHz Rust Audio OS). action: 'create' | 'get' | 'list'.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "get", "list"], "default": "list" },
                    "project_id": { "type": "string", "description": "Required when action=get" },
                    "name": { "type": "string", "description": "Required when action=create" },
                    "bpm": { "type": "number", "default": 128.0 },
                    "key_hint": { "type": "string", "description": "Optional key hint e.g. 'F# minor'" },
                    "seed": { "type": "integer", "description": "Deterministic project RNG seed" }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "imaginarium_forge_command",
            "Dispatch one or more AudioCommand mutations (set_tempo, create_track, upsert_pattern, patch_pattern_events, place_clip, set_param, set_mixer, set_lock, register_sample, upsert_bus, set_track_sends, upsert_automation_lane, remove_automation_lane, set_groove, upsert_track_fx, upsert_master_fx, remove_master_fx, set_tuning, etc.) through the unified full-duplex bus. Enforces LockMode (HardLock/SoftGuard) and emits DuplexEvents.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "actor": { "type": "string", "enum": ["agent", "human"], "default": "agent" },
                    "commands": { "type": "array", "items": { "type": "object" }, "minItems": 1, "description": "Ordered list of AudioCommand objects tagged by 'op'" }
                },
                "required": ["project_id", "commands"]
            }),
        ),
        tool(
            "imaginarium_forge_checkpoint",
            "Create, list, or rollback atomic Audio Forge project checkpoints for safe musical experimentation.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "list", "rollback"] },
                    "project_id": { "type": "string" },
                    "label": { "type": "string", "description": "Checkpoint label (action=create)" },
                    "checkpoint_id": { "type": "string", "description": "Target checkpoint_id (action=rollback)" }
                },
                "required": ["action", "project_id"]
            }),
        ),
        tool(
            "imaginarium_forge_render",
            "Deterministically render an Audio Forge project range [start_beat, end_beat) at 48 kHz stereo 24-bit WAV (plus optional per-track stems, full MIR RenderAnalysisReport, and spectrogram PNG) directly into the Imaginarium Library as native library:{job_id} assets ready for Screening Room, craft_video, or FastH3/music ref-audio.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "start_beat": { "type": "number", "default": 0.0 },
                    "end_beat": { "type": "number", "default": 16.0 },
                    "render_stems": { "type": "boolean", "default": false },
                    "analyze": { "type": "boolean", "default": false, "description": "Include full BS.1770 LUFS/True Peak, 7-band FFT, and stem frequency-masking clash RenderAnalysisReport" },
                    "spectrogram": { "type": "boolean", "default": false, "description": "Also render a compact log-frequency spectrogram PNG into library:{job_id}" },
                    "note": { "type": "string" }
                },
                "required": ["project_id"]
            }),
        ),
        tool(
            "imaginarium_forge_analyze",
            "Run pure-Rust MIR perception (ITU-R BS.1770-4 LUFS/LRA/4x True Peak, realfft 7-band spectrum, stereo & low-end correlation, stem-vs-stem frequency-masking clash detector, and optional spectrogram PNG -> library:{job_id}) on either an Audio Forge project range OR any standalone library:{job_id} / local audio file.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string", "description": "Audio Forge project_id (mutually exclusive with source)" },
                    "source": { "type": "string", "description": "Standalone library:{job_id} ref or local audio path (mutually exclusive with project_id)" },
                    "start_beat": { "type": "number", "default": 0.0 },
                    "end_beat": { "type": "number", "default": 16.0 },
                    "spectrogram": { "type": "boolean", "default": false, "description": "Export compact log-frequency spectrogram PNG into library:{job_id}" }
                }
            }),
        ),
        tool(
            "imaginarium_forge_audition",
            "Sub-50ms headless single-track patch audition: plays a short test phrase through one track's UniversalSynth with optional temporary parameter overrides, returning LUFS/True Peak, 7-band FFT, spectral centroid, internal synth probes, and optional library:{job_id} WAV + spectrogram PNG.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "track_id": { "type": "string" },
                    "phrase": {
                        "description": "Test phrase object (e.g. {\"kind\":\"bass_riff_c2\"}, {\"kind\":\"chord_c3_maj\"}, {\"kind\":\"arp16th\"}, {\"kind\":\"single_note\",\"note\":48}, {\"kind\":\"drum_hit\",\"note\":36}) or shorthand string",
                        "default": "bass_riff_c2"
                    },
                    "param_overrides": {
                        "type": "object",
                        "additionalProperties": { "type": "number" },
                        "description": "Temporary param_id -> float overrides applied only during audition (e.g. {\"cutoff\": 0.72})"
                    },
                    "seed": { "type": "integer" },
                    "save_to_library": { "type": "boolean", "default": false, "description": "Import audition WAV into library:{job_id} for Screening Room or ref-audio" },
                    "spectrogram": { "type": "boolean", "default": false, "description": "Import audition spectrogram PNG into library:{job_id}" }
                },
                "required": ["project_id", "track_id"]
            }),
        ),
        tool(
            "imaginarium_forge_sample",
            "Sample Forge & Mic Capture laboratory: ingest any library:{job_id} or local audio (with optional mic auto-trim), inspect pitch/BPM/transients, apply non-destructive SampleOp recipes (trim, strip_silence, normalize, fade, reverse, stretch_and_pitch via signalsmith-stretch, auto_tune_to_scale, build_seamless_loop, high_pass/low_pass), auto-slice with pure-Rust STFT spectral-flux slicer (+ optional BPM warp & SlicedKit track), convert hummed vocals to MIDI Pattern via pitch-core, or bounce tracks back to a playable chromatic Sampler.",
            json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["ingest", "inspect", "recipe", "auto_slice", "pitch_to_midi", "bounce"],
                        "description": "Sample Forge operation"
                    },
                    "project_id": { "type": "string" },
                    "sample_id": { "type": "string", "description": "Sample ID (or target_sample_id for action=bounce)" },
                    "source": { "type": "string", "description": "library:{job_id} or local audio/video path (action=ingest)" },
                    "auto_trim_mic": { "type": "boolean", "default": false, "description": "Auto-apply StripSilence + 75 Hz HighPass + -1 dBFS Normalize on ingest" },
                    "note": { "type": "string" },
                    "ops": { "type": "array", "items": { "type": "object" }, "description": "Ordered SampleOp objects tagged by 'op' (action=recipe)" },
                    "replace": { "type": "boolean", "default": false, "description": "Replace existing recipe chain instead of appending (action=recipe)" },
                    "sensitivity": { "type": "number", "default": 0.5, "description": "Slicer sensitivity 0.0..1.0 (action=auto_slice)" },
                    "min_slice_ms": { "type": "number", "default": 60.0, "description": "Minimum inter-slice distance in ms (action=auto_slice)" },
                    "choke_group": { "type": "integer", "description": "Optional choke group e.g. 1 for drum breaks (action=auto_slice)" },
                    "target_bpm": { "type": "number", "description": "Optional target BPM to warp break via signalsmith-stretch before slicing (action=auto_slice)" },
                    "create_kit_track_id": { "type": "string", "description": "Optional track_id to create a SlicedKit track (action=auto_slice)" },
                    "pattern_id": { "type": "string", "default": "hum_melody", "description": "Target Pattern ID (action=pitch_to_midi)" },
                    "bpm": { "type": "number", "description": "Quantization BPM (defaults to project BPM, action=pitch_to_midi)" },
                    "quantize_subdivision": { "type": "integer", "default": 4, "description": "Subdivisions per beat (4=16th, 2=8th, 0=free)" },
                    "preserve_microtiming": { "type": "boolean", "default": false },
                    "source_tracks": { "type": "array", "items": { "type": "string" }, "description": "Track IDs to bounce (empty = master mix, action=bounce)" },
                    "start_beat": { "type": "number", "default": 0.0, "description": "Bounce start beat (action=bounce)" },
                    "end_beat": { "type": "number", "default": 4.0, "description": "Bounce end beat (action=bounce)" },
                    "create_sampler_track_id": { "type": "string", "description": "Optional track_id to mount bounced sample as chromatic Sampler (action=bounce)" }
                },
                "required": ["action", "project_id", "sample_id"]
            }),
        ),
        tool(
            "imaginarium_forge_synth",
            "Discover and program native Audio Forge synths & live DSP scripts: list_models (Forge-37 VA, Circuit-Drums, Acid-Diode, FM-6Op + .syx, Phase-Warp PD/XY, Poly-BBD Chorus, Macro-24, Live DSP, SoundFont), inspect InstrumentManifest (controls/macros/probes), list_presets (30 Forge-37 patches, 8 FM-6Op patches, or 24 Macro engines), morph_presets between two named patches, or hot-evaluate a sandboxed algebraic Live Runtime DSP script onto a track.",
            json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list_models", "manifest", "list_presets", "morph_presets", "eval_dsp"]
                    },
                    "model_id": { "type": "string", "default": "forge37", "description": "Model ID ('forge37', 'circuit_drums', 'acid_diode', 'fm_6op', 'phase_warp', 'juno_bbd', 'macro24', 'hyper_matrix', 'partial_flock', 'eigen_mesh', 'chimera_splice', 'airway_vox', 'westcoast_fold', 'resonator_modal', 'aether_cloud', 'chip_fm', 'subharmonic_swarm', 'chaos_attractor', 'live_dsp')" },
                    "project_id": { "type": "string", "description": "Required for morph_presets and eval_dsp" },
                    "track_id": { "type": "string", "description": "Target track_id for morph_presets and eval_dsp" },
                    "preset_a": { "type": "string", "description": "Start preset name (morph_presets)" },
                    "preset_b": { "type": "string", "description": "End preset name (morph_presets)" },
                    "alpha": { "type": "number", "default": 0.5, "description": "Morph factor 0.0..1.0 (morph_presets)" },
                    "script": { "type": "string", "description": "Algebraic Live DSP expression e.g. '(saw(freq) + 0.5*sine(freq*0.5)) >> moog(param(\"cutoff\", 1200), 0.5) * env()' (eval_dsp)" },
                    "params": { "type": "object", "additionalProperties": { "type": "number" }, "description": "Initial param values (eval_dsp)" },
                    "audition": { "type": "boolean", "default": false, "description": "Run instant sub-50ms patch audition right after mounting live DSP script" }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "imaginarium_forge_clap",
            "Backwards-compatible alias for CLAP plugin discovery/introspection (prefer imaginarium_forge_plugin_scan / imaginarium_forge_plugin_inspect for unified CLAP + MIT VST3 support).",
            json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["scan", "inspect_params"]
                    },
                    "dirs": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional custom directories to scan for .clap bundles (action=scan)"
                    },
                    "plugin_path": { "type": "string", "description": "Path to .clap bundle (action=inspect_params)" },
                    "plugin_id": { "type": "string", "description": "CLAP plugin ID string from scan output (action=inspect_params)" }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "imaginarium_forge_plugin_scan",
            "Crash-isolated scan of installed CLAP (.clap) and MIT VST3 (.vst3) audio plugins across OS directories or custom dirs. Each bundle is probed in an isolated worker subprocess so buggy plugins never crash Audio Forge.",
            json!({
                "type": "object",
                "properties": {
                    "format": { "type": "string", "enum": ["all", "clap", "vst3"], "default": "all" },
                    "dirs": { "type": "array", "items": { "type": "string" }, "description": "Optional custom directories to scan" }
                }
            }),
        ),
        tool(
            "imaginarium_forge_plugin_load",
            "Mount a discovered .clap or .vst3 instrument plugin onto an Audio Forge project track with optional state_b64 checkpoint blob and initial params.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "track_id": { "type": "string" },
                    "name": { "type": "string" },
                    "plugin_path": { "type": "string", "description": "Path to .clap or .vst3 bundle" },
                    "plugin_id": { "type": "string", "description": "Plugin ID (CLAP ID or 32-hex VST3 TUID from plugin_scan)" },
                    "state_b64": { "type": "string", "description": "Optional base64 preset/state blob" },
                    "params": { "type": "object", "additionalProperties": { "type": "number" } },
                    "bus_id": { "type": "string" }
                },
                "required": ["project_id", "track_id", "plugin_path", "plugin_id"]
            }),
        ),
        tool(
            "imaginarium_forge_plugin_inspect",
            "Crash-isolated, paginated parameter introspection for any .clap or .vst3 plugin. Supports pipe-separated search filter (e.g. search='cutoff|filter|reverb') so large plugins stay compact.",
            json!({
                "type": "object",
                "properties": {
                    "plugin_path": { "type": "string" },
                    "plugin_id": { "type": "string" },
                    "search": { "type": "string", "description": "Case-insensitive pipe-separated filter e.g. 'cutoff|resonance|reverb'" },
                    "offset": { "type": "integer", "default": 0 },
                    "limit": { "type": "integer", "default": 40, "description": "Max params to return (1..250)" }
                },
                "required": ["plugin_path", "plugin_id"]
            }),
        ),
        tool(
            "imaginarium_forge_plugin_set",
            "Set one or more parameter values and/or restore a base64 state_b64 blob on a mounted .clap or .vst3 plugin track.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "track_id": { "type": "string" },
                    "params": { "type": "object", "additionalProperties": { "type": "number" }, "description": "Map of param ID/name -> value" },
                    "state_b64": { "type": "string", "description": "Optional base64 state blob to restore" }
                },
                "required": ["project_id", "track_id"]
            }),
        ),
        tool(
            "imaginarium_forge_evolve",
            "Post-Human Phase 7 Evolutionary Sound Discovery (audio_evolve_instrument): breed brand-new Hyper-Matrix 16x16 continuous-topology synth genomes in parallel across CPU cores via rayon against acoustic target objectives (spectral_centroid_hz, harmonicity_min, attack_sharpness, stereo_width, optional shimmer_hz). Exports top-k audition WAVs into library:{job_id} and optionally mounts the #1 winner straight onto a project track.",
            json!({
                "type": "object",
                "properties": {
                    "generations": { "type": "integer", "default": 24, "description": "Evolutionary generations (2..120)" },
                    "population": { "type": "integer", "default": 20, "description": "Candidates per generation (6..96)" },
                    "return_top_k": { "type": "integer", "default": 3, "description": "Top evolved mutant candidates to export as WAVs (1..8)" },
                    "seed": { "type": "integer", "default": 3875634695u64, "description": "Deterministic PRNG seed" },
                    "audition_note": { "type": "integer", "default": 57, "description": "MIDI note used during fitness evaluation & audition export" },
                    "target_profile": {
                        "type": "object",
                        "properties": {
                            "spectral_centroid_hz": {
                                "type": "array",
                                "items": { "type": "number" },
                                "minItems": 2,
                                "maxItems": 2,
                                "description": "Desired spectral centroid range [min_hz, max_hz]"
                            },
                            "harmonicity_min": { "type": "number", "default": 0.55 },
                            "attack_sharpness": { "type": "string", "enum": ["plucked", "percussive", "bowed", "pad"], "default": "plucked" },
                            "stereo_width": { "type": "number", "default": 0.45 },
                            "shimmer_hz": { "type": "number", "description": "Optional amplitude modulation shimmer rate in Hz" }
                        }
                    },
                    "project_id": { "type": "string", "description": "Optional project_id to mount the #1 evolved winner onto" },
                    "mount_track_id": { "type": "string", "description": "Optional track_id (with project_id) to mount the #1 evolved winner" }
                }
            }),
        ),
        tool(
            "imaginarium_forge_chimera",
            "Post-Human Phase 9 Sub-Acoustic DNA Cross-Breeding (chimera_breed): decompose 4 donor sources (library:{job_id}, local WAV paths, or live 'synth:<model_id>[:<preset>]' specs) into Excitation/Residual, Pitch Contour, 32-band Cepstral Body, and 24-partial Overtone genes, splice them into a unified ChimeraGenome ('chimera:<b64>'), export an audition WAV to library:{job_id}, and optionally mount the playable chimera_splice track onto a project.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "default": "chimera_hybrid", "description": "Name for the cross-bred Chimera instrument" },
                    "transient_from": { "type": "string", "description": "Donor for Gene 1 (Excitation/Residual transient): 'library:{job_id}', WAV path, or 'synth:<model_id>[:<preset>]'" },
                    "pitch_from": { "type": "string", "description": "Donor for Gene 2 (Pitch & micro-vibrato contour)" },
                    "body_from": { "type": "string", "description": "Donor for Gene 3 (32-band cepstral resonant body / formants)" },
                    "overtones_from": { "type": "string", "description": "Donor for Gene 4 (24-partial harmonic ratios & phase roughness)" },
                    "mutation_rate": { "type": "number", "default": 0.0, "description": "Organic cross-mutation factor (0.0..1.0)" },
                    "seed": { "type": "integer", "default": 73977743376393u64, "description": "Deterministic PRNG seed" },
                    "project_id": { "type": "string", "description": "Optional project_id to mount the cross-bred chimera_splice track onto" },
                    "mount_track_id": { "type": "string", "description": "Optional track_id (with project_id) to mount the Chimera track" }
                },
                "required": ["transient_from", "pitch_from", "body_from", "overtones_from"]
            }),
        ),
        tool(
            "imaginarium_forge_compare",
            "Mk1.2 Quantitative Seed-vs-Reference Acoustic X-Ray & Calibration Loop: compare any Audio Forge seed render against a Suno/Music3/ACE-Music cover or commercial reference track (exact 7-band + LUFS + LRA + Stereo Width + Flatness deltas + auto-derived eq3/air_exciter mastering recommendations), and log every datapoint with target_model & audio_weight metadata into calibration_log.jsonl (or action='history' to query logged calibration runs).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["compare", "history"], "default": "compare" },
                    "seed_source": { "type": "string", "description": "Audio Forge seed WAV/MP3 path or library:{job_id} (action=compare)" },
                    "reference_source": { "type": "string", "description": "Reference or AI-cover WAV/MP3 path or library:{job_id} (action=compare)" },
                    "seed_project_id": { "type": "string", "description": "Optional Audio Forge project ID provenance" },
                    "target_model": { "type": "string", "description": "Target audio model or reference label (e.g. 'suno-v5.5', 'minimax-music3', 'acemusic-flash')" },
                    "audio_weight": { "type": "number", "description": "Optional reference audio influence weight (0.0..1.0)" },
                    "style_prompt": { "type": "string", "description": "Optional style prompt used for AI cover" },
                    "notes": { "type": "string", "description": "Optional human/agent ear-check notes" },
                    "log_datapoint": { "type": "boolean", "default": true },
                    "limit": { "type": "integer", "default": 20, "description": "Max entries to return (action=history)" }
                }
            }),
        ),
        tool(
            "imaginarium_forge_events",
            "Read or drain unread full-duplex DuplexEvents (human knob nudges, LockMode changes/rejections, checkpoints, renders) from an Audio Forge project inbox.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "unread_only": { "type": "boolean", "default": true },
                    "mark_read": { "type": "boolean", "default": true }
                },
                "required": ["project_id"]
            }),
        ),
        tool(
            "imaginarium_visual_project",
            "Visual Forge Mk2 (Pure-Rust wgpu 30 + naga 30 GPU engine): create, inspect, or list Visual Forge projects, or list built-in MIT/Apache-2.0 WGSL showcase presets (obsidian_meridian, liquid_chrome_wave, aurora_ribbon, cyber_sub_reactor).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "get", "list", "presets"], "default": "list" },
                    "project_id": { "type": "string", "description": "Visual project ID (action=get)" },
                    "name": { "type": "string", "description": "Project title (action=create)" },
                    "width": { "type": "integer", "default": 1920, "description": "Render width px (action=create)" },
                    "height": { "type": "integer", "default": 1080, "description": "Render height px (action=create)" },
                    "fps": { "type": "integer", "default": 60, "description": "Target FPS (action=create)" },
                    "seed": { "type": "integer", "default": 42, "description": "Deterministic PRNG seed (action=create)" },
                    "preset_id": { "type": "string", "description": "Initial WGSL preset on layer 'bg' (default 'obsidian_meridian', or 'none')" },
                    "audio_project_id": { "type": "string", "description": "Optional linked Audio Forge project ID" },
                    "audio_source": { "type": "string", "description": "Optional linked audio file path or library:{job_id}" }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "imaginarium_visual_command",
            "Visual Forge Mk2: dispatch one or more atomic VisualCommands (upsert_layer, remove_layer, set_layer_blend, set_param, eval_wgsl_shader, upsert_binding, remove_binding, set_camera, upsert_macro_cue, trigger_macro_cue, link_audio, set_safety_policy, toggle_lock) enforcing LockMode and emitting VisualDuplexEvents.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "actor": { "type": "string", "enum": ["agent", "human"], "default": "agent" },
                    "command": { "type": "object", "description": "Single VisualCommand object (alternative to commands)" },
                    "commands": { "type": "array", "items": { "type": "object" }, "description": "Ordered batch of VisualCommands" }
                },
                "required": ["project_id"]
            }),
        ),
        tool(
            "imaginarium_visual_checkpoint",
            "Visual Forge Mk2: create, list, or rollback atomic scene checkpoints (vchk_*) for non-destructive co-creation.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "list", "rollback"], "default": "list" },
                    "project_id": { "type": "string" },
                    "label": { "type": "string", "description": "Human-readable checkpoint label (action=create)" },
                    "checkpoint_id": { "type": "string", "description": "vchk_* ID to restore (action=rollback)" }
                },
                "required": ["action", "project_id"]
            }),
        ),
        tool(
            "imaginarium_visual_eval_wgsl",
            "Visual Forge Mk2 Self-Healing WGSL Hot-Swap: validate agent-authored WGSL fragment shaders off-thread via naga 30 (returning exact user-line/column diagnostics without mutating the live layer on error) and hot-swap + auto-extract @param(name, min, max, default) UI sliders on success.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "layer_id": { "type": "string", "default": "bg" },
                    "code": { "type": "string", "description": "WGSL fragment shader body defining fn fs_main(in: VsOut) -> @location(0) vec4<f32> using standard u.time_beat_bpm_gain, u.res_lookahead, u.bands_0_3, u.bands_4_6_peak, param(i), prev_frame, prev_sampler" },
                    "entry_point": { "type": "string", "default": "fs_main" },
                    "feedback_taps": { "type": "integer", "default": 1, "description": "0 = stateless, 1..2 = ping-pong feedback persistence" },
                    "actor": { "type": "string", "enum": ["agent", "human"], "default": "agent" }
                },
                "required": ["project_id", "code"]
            }),
        ),
        tool(
            "imaginarium_visual_capture",
            "Visual Forge Mk2 Headless GPU Frame Capture & Critic: render a single frame at time_sec on the local wgpu GPU (Vulkan/Metal/DX12 or llvmpipe fallback), compute VisionTelemetry (luminance, contrast, clipped pixels, dominant hex palette, GPU frame time) + PhotosensitivityGovernor decision, and store the PNG in library:{job_id}.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "time_sec": { "type": "number", "default": 2.0 },
                    "width": { "type": "integer", "description": "Optional capture width override" },
                    "height": { "type": "integer", "description": "Optional capture height override" },
                    "audio_project_id": { "type": "string" },
                    "audio_source": { "type": "string", "description": "Optional audio file path or library:{job_id}" },
                    "bpm": { "type": "number" }
                },
                "required": ["project_id"]
            }),
        ),
        tool(
            "imaginarium_visual_render",
            "Visual Forge Mk2 Deterministic 60fps Audio-Reactive GPU Render ($0 API): extract frame-exact 7-band FFT + stem + lookahead telemetry from an Audio Forge project or any audio file (MP3/WAV/FLAC/library:{job_id}), render on the local wgpu GPU with PhotosensitivityGovernor protection, pipe straight to ffmpeg H.264 High MP4, and import into library:{job_id}.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "audio_project_id": { "type": "string", "description": "Optional Audio Forge project ID (overrides project link)" },
                    "audio_source": { "type": "string", "description": "Optional local audio file path or library:{job_id} (MP3/WAV/FLAC/OGG)" },
                    "start_s": { "type": "number", "default": 0.0, "description": "Start offset in seconds for audio_source" },
                    "duration_s": { "type": "number", "description": "Clip duration in seconds (default full audio_source or 8.0s synthetic)" },
                    "start_beat": { "type": "number", "description": "Start beat for audio_project_id" },
                    "end_beat": { "type": "number", "description": "End beat for audio_project_id" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "fps": { "type": "integer" },
                    "bpm": { "type": "number" },
                    "note": { "type": "string" },
                    "pass": {
                        "type": "string",
                        "enum": ["beauty", "beauty_alpha", "edges", "depth", "flow"],
                        "default": "beauty",
                        "description": "Primary output pass: beauty (H.264 MP4), beauty_alpha (transparent VP9 yuva420p WebM for craft_video overlays), edges (Sobel contours for V2V/Ref2VA), depth (pseudo-depth map), or flow (dense HSV optical flow)"
                    },
                    "extra_passes": {
                        "type": "array",
                        "items": { "type": "string", "enum": ["beauty", "beauty_alpha", "edges", "depth", "flow"] },
                        "description": "Optional additional passes exported simultaneously in the SAME GPU sweep!"
                    },
                    "alpha_luma_threshold": {
                        "type": "number",
                        "default": 0.06,
                        "description": "Luma-key floor (0.02..0.35) for beauty_alpha VP9 transparency"
                    }
                },
                "required": ["project_id"]
            }),
        ),
        tool(
            "imaginarium_visual_events",
            "Visual Forge Mk2: read or drain unread VisualDuplexEvents (human gestures, lock changes, shader compile/errors, safety clamps, render completions) from a Visual Forge project inbox.",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "unread_only": { "type": "boolean", "default": true },
                    "mark_read": { "type": "boolean", "default": true }
                },
                "required": ["project_id"]
            }),
        ),
        tool(
            "imaginarium_visual_isf",
            "Visual Forge Mk2 Phase V3 Pure-Rust ISF v2.0 Transpiler (GLSL -> naga 30 -> WGSL): list built-in MIT ISF v2.0 shaders, transpile any MIT/CC0 ISF .fs shader (with auto-extracted INPUTS -> @param knobs), or hot-load it live onto a Visual Forge layer.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list_builtin", "transpile", "load"], "default": "list_builtin" },
                    "project_id": { "type": "string", "description": "Visual project ID (action=load)" },
                    "layer_id": { "type": "string", "default": "bg", "description": "Target layer ID (action=load)" },
                    "source": { "type": "string", "description": "Built-in ISF ID (isf_chromatic_vortex, isf_plasma_lattice), local .fs file path, or inline ISF v2.0 source starting with /*{ ... }*/" },
                    "actor": { "type": "string", "enum": ["agent", "human"], "default": "agent" }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "imaginarium_visual_evolve",
            "Visual Forge Mk2 Phase V4 Evolutionary Look Discovery: breed @param(...) uniform genomes directly on the GPU against luminance, contrast, kinetic motion energy, color harmony, and photosafety targets, export top-k 640x360 preview cards to library:{job_id}, and optionally hot-mount the #1 winner onto the project!",
            json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "generations": { "type": "integer", "default": 8, "description": "Evolutionary generations (2..30)" },
                    "population": { "type": "integer", "default": 10, "description": "Genomes per generation (4..32)" },
                    "return_top_k": { "type": "integer", "default": 3, "description": "Top evolved looks to export as 640x360 PNG previews (1..6)" },
                    "seed": { "type": "integer", "default": 215878099244306u64 },
                    "mount_winner": { "type": "boolean", "default": true, "description": "Auto-checkpoint and mount the #1 evolved uniform genome onto the project" },
                    "target_profile": {
                        "type": "object",
                        "properties": {
                            "target_luminance": { "type": "number", "default": 0.26 },
                            "min_contrast": { "type": "number", "default": 6.5 },
                            "min_motion_energy": { "type": "number", "default": 0.05 },
                            "target_color_diversity": { "type": "number", "default": 0.45 },
                            "max_clipped_ratio": { "type": "number", "default": 0.04 },
                            "require_photosafe": { "type": "boolean", "default": true }
                        }
                    }
                },
                "required": ["project_id"]
            }),
        ),
        tool(
            "imaginarium_visual_io",
            "Visual Forge Mk2 Phase V5 Pro VJ Protocols & Room Lighting: inspect OSC/DMX/sACN/WLED/MIDI/OMT/Syphon/Spout2 capabilities (action=status), list MIDI controllers (action=midi_devices), send UDP OSC messages (action=osc_send), send Art-Net 4 / sACN E1.31 / WLED DDP lighting frames (action=dmx_send), or sample a project's live GPU dominant color and sync room lights (action=sync_lights).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["status", "midi_devices", "osc_send", "dmx_send", "sync_lights"], "default": "status" },
                    "project_id": { "type": "string", "description": "Visual project ID (action=sync_lights)" },
                    "target": { "type": "string", "description": "Destination host:port (e.g. 127.0.0.1:9000 for OSC, 192.168.0.50:6454 for Art-Net, :5568 for sACN, :4048 for WLED DDP)" },
                    "address": { "type": "string", "description": "OSC address starting with '/' (action=osc_send)" },
                    "args": { "type": "array", "description": "Typed OSC arguments (numbers, booleans, strings) for action=osc_send" },
                    "protocol": { "type": "string", "enum": ["artnet", "sacn", "wled_ddp"], "default": "wled_ddp" },
                    "universe": { "type": "integer", "default": 1 },
                    "channels": { "type": "array", "items": { "type": "integer" }, "description": "Explicit DMX512 channel values 0..255" },
                    "color_hex": { "type": "string", "description": "Hex RGB color (e.g. '#EEBA58') for WLED / DMX fill or override" },
                    "led_count": { "type": "integer", "description": "LED count for WLED DDP color fill (default 30)" },
                    "brightness": { "type": "number", "default": 1.0 }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "imaginarium_video_forge",
            "Pure-Rust Video-Forge (zero Python, zero ComfyUI): MiniMax H3 .safetensors LoRA inspection, selective 52-block/refiner surgery & rank-concatenated multi-LoRA composition (lora_list, lora_inspect, lora_export, lora_compose), 5+17k & 40 Hz continuation/loop timeline & sigma planner (timeline_plan), 5-mode audio-reactive (1,4,4,4,4) envelope & PNG chart (audio_envelope), O(W*H) 2D EDT spatial mask profiler & 3-panel preview (mask_profile), 2-stage SQLite-cached Gemini FFLF/Img2Vid auto-prompt batching (autoprompt), and alternating [S_i] ⇄ [B_k] multi-clip chain projects with 4 bridge strategies (endpoint_fl2va, continue_from_chain, timeline_guide_clips, latent_mask_seam), non-cascading selective rerolls + Screening Room TimelineNote timestamp ingestion (project_reroll), master cut assembly (project_render), 1-click Screening Room publishing (project_publish_review), and atomic checkpoints.",
            json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": [
                            "lora_list",
                            "lora_inspect",
                            "lora_export",
                            "lora_compose",
                            "timeline_plan",
                            "audio_envelope",
                            "mask_profile",
                            "autoprompt",
                            "project_list",
                            "project_get",
                            "project_create",
                            "project_autoprompt",
                            "project_reroll",
                            "project_render",
                            "project_publish_review",
                            "checkpoint_list",
                            "checkpoint_create",
                            "checkpoint_rollback"
                        ]
                    },
                    "filename": { "type": "string", "description": "Confined leaf .safetensors filename inside {IMAGINARIUM_HOME}/loras/ (action=lora_inspect)" },
                    "source": { "type": "string", "description": "Source leaf .safetensors filename in loras/ (action=lora_export)" },
                    "output": { "type": "string", "description": "Output leaf .safetensors filename in loras/ (action=lora_export, lora_compose)" },
                    "strength": { "type": "number", "default": 1.0, "description": "Global LoRA scale baked into lora_B (action=lora_export)" },
                    "preset": { "type": "string", "description": "H3 LoRA preset (full|late_mlp_refiner|main_blocks_only|motion_peak_34_37|mid_style_12_32|attn_only|mlp_only) for lora_export, OR Gemini system prompt preset (fflf_cinematic|fflf_surreal|img2vid_motion|audio_reactive_mv) for autoprompt" },
                    "selection": { "type": "object", "description": "Optional fine-grained H3BlockSelection {main_blocks, refiner_blocks, attn_qkv, attn_out, mlp_fc1, mlp_fc2}" },
                    "recipe": { "type": "object", "description": "Optional H3LoraRecipe per-block/component multipliers" },
                    "base_schedule": { "type": "string", "description": "Optional schedule tag stored in exported .safetensors __metadata__" },
                    "inputs": { "type": "array", "items": { "type": "object" }, "description": "Array of {source, strength?, preset?, selection?, recipe?} for action=lora_compose" },
                    "output_dtype": { "type": "string", "enum": ["BF16", "F16", "F32"], "description": "Target tensor dtype for action=lora_compose" },
                    "overwrite": { "type": "boolean", "default": false },
                    "anchor_count": { "type": "integer", "default": 2, "description": "Source anchor count (action=timeline_plan)" },
                    "window_frames": { "type": "integer", "default": 124, "description": "H3 5+17k window frames (action=timeline_plan or project_create)" },
                    "bridge_frames": { "type": "integer", "default": 73, "description": "H3 5+17k bridge frames (action=project_create)" },
                    "context_frames": { "type": "integer", "default": 22, "description": "H3 5+17k continuation overlap frames (action=timeline_plan or project_create)" },
                    "loop_all": { "type": "boolean", "default": false, "description": "Close N -> 1 seamless loop (action=timeline_plan, autoprompt, project_create)" },
                    "closing_extra_frames": { "type": "integer", "default": 0 },
                    "endpoint_inset_frames": { "type": "integer", "default": 0 },
                    "skip_every_fourth_inset": { "type": "boolean", "default": false },
                    "song_start_seconds": { "type": "number", "default": 0.0 },
                    "sigma_preset": { "type": "string", "enum": ["t2v_max_surreal_6", "t2v_balanced_7", "t2v_safest_8", "i2v_surreal_7", "i2v_safe_surreal_8"] },
                    "steps": { "type": "integer", "default": 20 },
                    "audio_source": { "type": "string", "description": "library:{job_id} audio track (action=audio_envelope)" },
                    "mask_source": { "type": "string", "description": "library:{job_id} PNG mask (action=mask_profile)" },
                    "spec": { "type": "object", "description": "H3AudioEnvelopeSpec (action=audio_envelope) or H3MaskProfileSpec (action=mask_profile)" },
                    "import_chart": { "type": "boolean", "default": true },
                    "import_preview": { "type": "boolean", "default": true },
                    "anchors": { "type": "array", "items": { "type": "string" }, "description": "Ordered library:{job_id} anchor frames for action=autoprompt" },
                    "use_shared_guidance": { "type": "boolean", "default": false },
                    "shared_guidance": { "type": "string" },
                    "pair_guidances": { "type": "array", "items": { "type": "string" } },
                    "loop_guidance": { "type": "string" },
                    "lora_trigger": { "type": "string" },
                    "shared_audio_prompt": { "type": "string" },
                    "wrap_h3_fl2va_duration_s": { "type": "number" },
                    "model": { "type": "string", "description": "Gemini model override (autoprompt/project_autoprompt) or video model (project_create, default minimax-h3-omni)" },
                    "thinking_level": { "type": "string", "enum": ["minimal", "medium", "high"] },
                    "seed": { "type": "integer" },
                    "base_seed": { "type": "integer" },
                    "force_refresh": { "type": "boolean", "default": false },
                    "project_id": { "type": "string", "description": "Video-Forge project ID (action=project_get, project_autoprompt, project_reroll, project_render, project_publish_review, checkpoint_*)" },
                    "name": { "type": "string", "description": "Project name (action=project_create)" },
                    "aspect_ratio": { "type": "string" },
                    "resolution": { "type": "string" },
                    "bridge_strategy": { "type": "string", "enum": ["endpoint_fl2va", "continue_from_chain", "timeline_guide_clips", "latent_mask_seam"] },
                    "loras": { "type": "array", "items": { "type": "object" }, "description": "Array of {name, filename, scale} LoRAs for action=project_create" },
                    "master_audio_job_id": { "type": "string", "description": "Optional master song library:{job_id} for 40 Hz stem lock & zero-drift muxing" },
                    "audio_mode": { "type": "string", "enum": ["auto", "lock_source"] },
                    "sources": { "type": "array", "items": { "type": "object" }, "description": "Ordered VideoForgeCreateSourceInput objects {label?, anchor_media?, last_frame_media?, existing_video_job_id?, reference_images?, reference_videos?, reference_audios?, user_guidance?, prompt?, frames?, seed?} for action=project_create" },
                    "slot_ids": { "type": "array", "items": { "type": "string" }, "description": "Slots to selectively reroll without cascading (e.g. ['source:1', 'bridge:0']) for action=project_reroll" },
                    "timeline_notes": { "type": "array", "items": { "type": "object" }, "description": "Timestamped Screening Room notes [{timestamp_s, note}] auto-mapped to source/bridge slots (action=project_reroll)" },
                    "review_id": { "type": "string", "description": "Screening Room review_id to ingest verdict + timeline_notes from (action=project_reroll)" },
                    "ingest_active_review": { "type": "boolean", "default": false },
                    "assemble_master": { "type": "boolean", "default": true, "description": "Assemble zero-drift master cut via craft_video after rendering dirty slots (action=project_render)" },
                    "question": { "type": "string", "description": "Optional Screening Room reviewer question (action=project_publish_review)" },
                    "checkpoint_id": { "type": "string", "description": "Checkpoint ID (action=checkpoint_rollback)" },
                    "label": { "type": "string", "description": "Checkpoint label (action=checkpoint_create)" }
                },
                "required": ["action"]
            }),
        ),
    ]
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema
    })
}
