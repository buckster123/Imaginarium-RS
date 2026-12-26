//! Imaginarium core — xAI Imagine client, capability matrix, config, jobs, local library.

pub use audio_analyze;
pub use audio_clap;
pub use audio_core;
pub use audio_sample_forge;
pub use audio_synths;
pub use visual_core;
pub use visual_engine;
pub use visual_io;

pub mod audio_analysis;
pub mod audio_forge;
pub mod audio_gen;
pub mod audio_semantic;
pub mod blender;
pub mod client;
pub mod config;
pub mod craft_video;
pub mod error;
pub mod estimate;
pub mod fal;
pub mod google;
pub mod jobs;
pub mod library;
pub mod minimax_omni;
pub mod models;
pub mod paths;
pub mod provider;
pub mod rate_limit;
pub mod reviews;
pub mod sample_forge;
pub mod speech;
pub mod subprocess;
pub mod svg_render;
pub mod tokens;
pub mod types;
pub mod video_forge;
pub mod video_qa;
pub mod visual_bridge;
pub mod visual_forge;
pub mod wan_animate;

pub use audio_forge::{
    analyze_audio_source_to_library, analyze_project_to_library, audition_track_to_library,
    chimera_breed_to_library, clap_inspect_plugin_params, clap_scan_plugins,
    compare_audio_reference_and_log, eval_live_dsp_on_track, evolve_instrument_to_library,
    morph_forge37_into_track, open_forge_store, parse_audition_phrase_str,
    parse_audition_phrase_value, plugin_inspect_external, plugin_load_track, plugin_scan_external,
    plugin_set_params, read_calibration_history, render_project_to_library,
    render_project_to_library_with_analysis, validate_confined_audio_asset_path,
    ForgeAuditionLibraryResult, ForgeCalibrationHistory, ForgeChimeraBreedRequest,
    ForgeChimeraBreedResult, ForgeCompareReferenceRequest, ForgeEvolveCandidateExport,
    ForgeEvolveLibraryResult, ForgeLiveDspResult, ForgeRenderLibraryResult, ForgeStemExport,
};
pub use audio_gen::{
    build_acestep_cpp_lm_payload, build_acestep_python_payload, build_music3_payload,
    build_sa3_payload, lint_music3_prompt, lint_sa3_prompt, music3_frames_for_duration,
    MusicGenerateRequest, SfxGenerateRequest,
};
pub use audio_semantic::{
    analyze_audio_hybrid, resolve_audio_analysis_model, SemanticAudioOptions,
    DEFAULT_AUDIO_ANALYSIS_MODEL,
};
pub use client::VideoKeyframe;
pub use config::Config;
pub use error::{Error, Result};
pub use fal::FalClient;
pub use google::GoogleClient;
pub use minimax_omni::MinimaxOmniClient;
pub use minimax_omni::MinimaxOmniClient as VllmOmniClient;
pub use models::{
    catalog, catalog_for_license_tier, default_video_model_for, h3_dimensions_for,
    normalize_h3_prompt_tags, open_video_dimensions_for, parse_optional_image_background,
    parse_optional_image_output_format, parse_optional_image_quality,
    parse_optional_thinking_level, parse_reference_audios, snap_frame_count,
    validate_h3_prompt_tags, validate_image, validate_image_extras, validate_image_power_options,
    validate_image_quality, validate_video, validate_video_generate, validate_wan_animate_prompt,
    ImageBackground, ImageOutputFormat, ImageQuality, LicenseTier, ModelId, ModelInfo, ProviderId,
    ThinkingLevel, VideoMode, VideoValidation, MAX_VIDEO_KEYFRAMES,
};
pub use provider::{MediaProvider, ProviderRouter, ProviderStatus};
pub use rate_limit::{is_paid_upstream, RateLimiter};
pub use sample_forge::{
    apply_sample_recipe_in_project, auto_slice_sample_in_project,
    bounce_tracks_to_sample_in_project, ingest_sample_to_project, inspect_sample_in_project,
    pitch_to_midi_in_project, upload_mic_audio_to_project, ForgeBounceResult, ForgeSliceResult,
};
pub use speech::SpeechGenerateRequest;
pub use svg_render::{
    detect_svg_renderer, render_svg_to_library, SvgPreset, SvgRenderRequest, SvgRendererStatus,
};
pub use tokens::{
    extract_presented_token, is_loopback_bind, AuthIdentity, AuthSource, TokenMintResult,
    TokenRecord, TokenScope, TokenStore,
};
pub use types::*;
pub use types::{ControlConditioning, ControlType};
pub use video_forge::{
    audio_tick, build_h3_preset_sigmas, build_h3_seam_noise_masks, canonical_h3_keys,
    compose_h3_loras, edt_2d, export_selective_lora, extract_h3_audio_envelope,
    extract_h3_audio_envelope_from_file, fit_flow_context, floor_h3_frames, inspect_h3_lora,
    list_confined_loras, loop_closing_window, parse_h3_lora_recipe_json, parse_timecode_seconds,
    pixel_frame_to_latent_index, plan_h3_continuation_chain, pool_masks_to_h3_latent_patches,
    profile_mask_2d, profile_png_mask_file, render_audio_envelope_chart_png,
    render_mask_profile_preview_png, resolve_confined_lora_path, resolve_remote_vllm_lora_path,
    slice_h3_audio_stem_wav, snap_flf_endpoint_inset, snap_h3_frames, snap_h3_seconds,
    time_shift_audio_sigma, trim_h3_loop_output_mp4, validate_safe_lora_filename,
    video_latent_steps, H3AlphaConvention, H3AudioEnvelopeMode, H3AudioEnvelopeReport,
    H3AudioEnvelopeSpec, H3AudioStemSlice, H3BlockSelection, H3ChainPlan, H3ChainScheduleSpec,
    H3LoopTrimReport, H3LoraComposeInput, H3LoraComposeReport, H3LoraComposeRequest,
    H3LoraExportReport, H3LoraExportRequest, H3LoraFileEntry, H3LoraInspection, H3LoraModuleInfo,
    H3LoraPreset, H3LoraRecipe, H3MaskCurve, H3MaskProfileMode, H3MaskProfileSpec, H3PlannedCycle,
    H3ProfiledMask2d, H3SeamMaskSpec, H3SeamNoiseMasks, H3SigmaPreset, H3SigmaSchedule,
    SafetensorsDtype, H3_AUDIO_TICK_HZ, H3_CANONICAL_MODULE_COUNT, H3_FPS, H3_FRAME_PER_TOKEN,
    H3_LINEAR_SUFFIXES, H3_MAIN_BLOCKS, H3_MAX_SNAP_FRAMES, H3_REFINER_BLOCKS,
};
pub use video_qa::{
    detect_video_qa_capability, resolve_local_or_library_video, run_video_qa, QaAction,
    VideoQaCapability, VideoQaReport, VideoQaRequest,
};
pub use visual_forge::{
    open_visual_store, visual_apply_commands, visual_capture_frame_to_library,
    visual_checkpoint_create, visual_checkpoint_list, visual_checkpoint_rollback,
    visual_create_project, visual_eval_wgsl_on_layer, visual_evolve_look_to_library,
    visual_get_project, visual_list_anatomy_presets, visual_list_isf_shaders, visual_list_presets,
    visual_list_projects, visual_load_isf_on_layer, visual_project_audio_path,
    visual_project_shader_bundle, visual_project_shader_bundle_for, visual_read_events,
    visual_render_clip_to_library, visual_sync_project_lights, visual_transpile_isf,
    ProjectShaderBundle, VisualCaptureLibraryResult, VisualCaptureRequest, VisualCommandsResult,
    VisualCreateProjectRequest, VisualEvalWgslResult, VisualEvolveCandidateExport,
    VisualEvolveLibraryResult, VisualLoadIsfResult, VisualPassExport, VisualRenderLibraryResult,
    VisualRenderRequest, VisualSyncLightsResult,
};
pub use wan_animate::WanAnimateClient;

/// Crate / product version (workspace package version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default HTTP listen address for `imaginarium serve` (loopback).
pub const DEFAULT_BIND: &str = "127.0.0.1:8791";

/// Product name.
pub const PRODUCT: &str = "Imaginarium-RS";
