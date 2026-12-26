//! Pure-Rust MiniMax H3 & Open-Video `Video-Forge` subsystem.
//!
//! Zero ComfyUI, zero Python:
//! - [`h3_lora`]: Pure-Rust `.safetensors` H3 LoRA inspector, 208-target block/projection
//!   surgeon (`export_selective_lora`), and additive rank-growing multi-LoRA composer
//!   (`compose_h3_loras`) with confined `{IMAGINARIUM_HOME}/loras/` storage.
//! - [`h3_timeline`]: `5 + 17k` & `40 Hz` drift-free timeline/loop/inset planner, lossless
//!   40 Hz audio stem WAV slicer, post-decode closed-loop overlap trimmer, 5 curated T2V/I2V
//!   sigma/shift presets, and `1/256`-quantized per-token cosine seam noise masks.
//! - [`h3_audio_envelope`]: 5-mode periodic-Hann `realfft` `(1, 4, 4, 4, 4)` audio-reactive
//!   envelope extractor + `960×360` dual-panel PNG diagnostic chart.
//! - [`h3_masks`]: Felzenszwalb-Huttenlocher `O(W * H)` exact 2D Euclidean Distance Transform
//!   spatial mask profiler (`interior_gradient`, `outward_overlap`, `gaussian`, `average_inside`)
//!   + 3-panel comparison preview PNG.
//! - [`h3_gemini_batch`]: Stage-A/Stage-B Gemini `FFLF` & `Img2Vid` auto-prompt batcher with
//!   per-pair WAL SQLite SHA-256 caching and `JobStore` spend-ledger accounting.
//! - [`chain`]: Persistent `VideoForgeProject` `[S_i] ⇄ [B_k]` multi-clip chain, 4-strategy
//!   seam bridger, non-cascading selective reroll planner, LAN Screening Room Co-Op v2
//!   `TimelineNote` timestamp-to-slot resolver, and zero-drift `craft_video` master assembler.
//!
//! Attribution:
//! Portions of the MiniMax H3 208-target LoRA key canonicalization, per-module recipe contract,
//! alpha-absent additive rank composition, `5 + 17k` / `40 Hz` timeline & loop math, curated
//! sigma schedules, audio-reactive `(1, 4, 4, 4, 4)` envelope pooling, spatial mask profiling,
//! `FFLF`/`Img2Vid` system prompts, and non-cascading selective segment reroll algorithms are
//! clean-room Rust ports adapted from `ComfyUI-MiniMaxH3-Experiment`
//! (`Copyright (c) 2026 kentskooking`, MIT License).

pub mod chain;
pub mod h3_audio_envelope;
pub mod h3_gemini_batch;
pub mod h3_lora;
pub mod h3_masks;
pub mod h3_timeline;

pub use chain::{
    autoprompt_video_forge_project, build_master_video_timeline, compute_planned_slot_spans,
    ingest_screening_verdict_for_project, plan_selective_reroll, publish_project_to_screening_room,
    render_video_forge_project, AssembledSlotSpan, SegmentDirtyState, SegmentTake,
    SelectiveRerollPlan, VideoBridgeSegment, VideoForgeBridgeStrategy, VideoForgeCheckpointInfo,
    VideoForgeCreateRequest, VideoForgeCreateSourceInput, VideoForgeProject,
    VideoForgeProjectSummary, VideoForgeRenderReport, VideoForgeStore, VideoSourceSegment,
};
pub use h3_audio_envelope::{
    extract_h3_audio_envelope, extract_h3_audio_envelope_from_file,
    render_audio_envelope_chart_png, H3AudioEnvelopeMode, H3AudioEnvelopeReport,
    H3AudioEnvelopeSpec,
};
pub use h3_gemini_batch::{
    apply_stage_b_h3_wrappers, compose_gemini_pair_instruction, compute_gemini_pair_cache_key,
    resolve_gemini_autoprompt_model, run_h3_gemini_autoprompt_batch, H3GeminiBatchReport,
    H3GeminiBatchRequest, H3GeminiPairPrompt, H3SystemPromptPreset,
};
pub use h3_lora::{
    canonical_h3_keys, compose_h3_loras, export_selective_lora, inspect_h3_lora,
    list_confined_loras, parse_h3_lora_recipe_json, resolve_confined_lora_path,
    resolve_remote_vllm_lora_path, validate_safe_lora_filename, H3AlphaConvention,
    H3BlockSelection, H3LoraComposeInput, H3LoraComposeReport, H3LoraComposeRequest,
    H3LoraExportReport, H3LoraExportRequest, H3LoraFileEntry, H3LoraInspection, H3LoraModuleInfo,
    H3LoraPreset, H3LoraRecipe, SafetensorsDtype, H3_CANONICAL_MODULE_COUNT, H3_LINEAR_SUFFIXES,
    H3_MAIN_BLOCKS, H3_REFINER_BLOCKS,
};
pub use h3_masks::{
    edt_2d, pool_masks_to_h3_latent_patches, profile_mask_2d, profile_png_mask_file,
    render_mask_profile_preview_png, H3MaskCurve, H3MaskProfileMode, H3MaskProfileSpec,
    H3ProfiledMask2d,
};
pub use h3_timeline::{
    audio_tick, build_h3_preset_sigmas, build_h3_seam_noise_masks, fit_flow_context,
    floor_h3_frames, loop_closing_window, parse_timecode_seconds, pixel_frame_to_latent_index,
    plan_h3_continuation_chain, slice_h3_audio_stem_wav, snap_flf_endpoint_inset, snap_h3_frames,
    snap_h3_seconds, time_shift_audio_sigma, trim_h3_loop_output_mp4, video_latent_steps,
    H3AudioStemSlice, H3ChainPlan, H3ChainScheduleSpec, H3LoopTrimReport, H3PlannedCycle,
    H3SeamMaskSpec, H3SeamNoiseMasks, H3SigmaPreset, H3SigmaSchedule, H3_AUDIO_TICK_HZ, H3_FPS,
    H3_FRAME_PER_TOKEN, H3_MAX_SNAP_FRAMES,
};
