//! HTTP route handlers.

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::stream::Stream;
use imaginarium_core::client::{
    ImageDecomposeRequest, ImageEditRequest, ImageGenerateRequest, ImageUpscaleRequest,
    ResponseFormat, VideoEditRequest, VideoExtendRequest, VideoGenerateRequest, VideoKeyframe,
};
use imaginarium_core::estimate;
use imaginarium_core::jobs::JobStore;
use imaginarium_core::library::{audio_from_node_input, media_from_node_input};
use imaginarium_core::models::{
    parse_model_selector, parse_optional_image_background, parse_optional_image_output_format,
    parse_optional_image_quality, parse_optional_thinking_level, validate_image,
    validate_image_extras, validate_image_power_options, ModelId,
};
use imaginarium_core::tokens::TokenScope;
use imaginarium_core::types::{JobId, JobMode, JobResult, JobStatus, MediaRef};
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::auth::{health, require_auth, RequestAuth};
use crate::{job_content_path, AppState, DEFAULT_JSON_BODY_LIMIT, MAX_MEDIA_BODY_LIMIT};

mod audio_forge;
mod craft_reviews;
mod media_jobs;
#[cfg(test)]
mod tests;
mod video_forge;
mod visual_forge;

use self::{audio_forge::*, craft_reviews::*, media_jobs::*, video_forge::*, visual_forge::*};

pub fn public_router() -> Router {
    Router::new().route("/health", get(health))
}

pub fn api_router(state: AppState) -> Router {
    let heavy_upload_limit = DefaultBodyLimit::max(MAX_MEDIA_BODY_LIMIT);
    Router::new()
        .route("/v1/models", get(models))
        .route("/v1/estimate", post(estimate_handler))
        .route("/v1/images/generations", post(image_gen))
        .route(
            "/v1/images/edits",
            post(image_edit).layer(heavy_upload_limit),
        )
        .route(
            "/v1/images/decompose",
            post(image_decompose).layer(heavy_upload_limit),
        )
        .route(
            "/v1/images/upscale",
            post(image_upscale).layer(heavy_upload_limit),
        )
        .route(
            "/v1/videos/generations",
            post(video_gen).layer(heavy_upload_limit),
        )
        .route(
            "/v1/videos/edits",
            post(video_edit).layer(heavy_upload_limit),
        )
        .route(
            "/v1/videos/extensions",
            post(video_extend).layer(heavy_upload_limit),
        )
        .route("/v1/videos/extract-frame", post(video_extract_frame))
        .route("/v1/videos/qa", post(video_qa_handler))
        .route("/v1/audio/analyze", post(audio_analyze))
        .route("/v1/audio/slice", post(audio_slice))
        .route("/v1/audio/speech", post(audio_speech))
        .route(
            "/v1/audio/music",
            post(audio_music).layer(heavy_upload_limit),
        )
        .route("/v1/audio/sfx", post(audio_sfx).layer(heavy_upload_limit))
        .route("/v1/jobs", get(jobs_list))
        .route("/v1/jobs/{id}", get(jobs_get))
        .route("/v1/jobs/{id}/wait", post(jobs_wait))
        .route("/v1/library/{id}/content", get(library_content))
        .route("/v1/library/{id}/thumb", get(library_thumb))
        .route(
            "/v1/library/import",
            post(library_import).layer(heavy_upload_limit),
        )
        .route(
            "/v1/craft/video/render",
            post(craft_video_render).layer(heavy_upload_limit),
        )
        .route("/v1/craft/blender/presets", get(craft_blender_presets))
        .route("/v1/craft/blender/render", post(craft_blender_render))
        .route("/v1/craft/svg/presets", get(craft_svg_presets))
        .route(
            "/v1/craft/svg/render",
            post(craft_svg_render).layer(heavy_upload_limit),
        )
        .route("/v1/tokens", get(tokens_list).post(tokens_create))
        .route("/v1/tokens/{id}", delete(tokens_revoke))
        .route("/v1/reviews", get(reviews_list).post(reviews_create))
        .route(
            "/v1/audio-forge/projects",
            get(forge_projects_list).post(forge_projects_create),
        )
        .route("/v1/audio-forge/projects/{id}", get(forge_project_get))
        .route(
            "/v1/audio-forge/projects/{id}/commands",
            post(forge_project_commands),
        )
        .route(
            "/v1/audio-forge/projects/{id}/checkpoints",
            get(forge_checkpoints_list).post(forge_checkpoints_create),
        )
        .route(
            "/v1/audio-forge/projects/{id}/checkpoints/{chk_id}/rollback",
            post(forge_checkpoint_rollback),
        )
        .route(
            "/v1/audio-forge/projects/{id}/render",
            post(forge_project_render),
        )
        .route(
            "/v1/audio-forge/projects/{id}/analyze",
            post(forge_project_analyze),
        )
        .route(
            "/v1/audio-forge/projects/{id}/audition",
            post(forge_project_audition),
        )
        .route("/v1/audio-forge/analyze-source", post(forge_analyze_source))
        .route(
            "/v1/audio-forge/projects/{id}/samples/ingest",
            post(forge_sample_ingest),
        )
        .route(
            "/v1/audio-forge/projects/{id}/samples/upload-mic",
            post(forge_sample_upload_mic).layer(heavy_upload_limit),
        )
        .route(
            "/v1/audio-forge/projects/{id}/samples/{sample_id}/inspect",
            get(forge_sample_inspect),
        )
        .route(
            "/v1/audio-forge/projects/{id}/samples/{sample_id}/audio",
            get(forge_sample_audio),
        )
        .route(
            "/v1/audio-forge/projects/{id}/samples/{sample_id}/recipe",
            post(forge_sample_recipe),
        )
        .route(
            "/v1/audio-forge/projects/{id}/samples/{sample_id}/slice",
            post(forge_sample_slice),
        )
        .route(
            "/v1/audio-forge/projects/{id}/samples/{sample_id}/pitch-to-midi",
            post(forge_sample_pitch_to_midi),
        )
        .route(
            "/v1/audio-forge/projects/{id}/samples/bounce",
            post(forge_sample_bounce),
        )
        .route("/v1/audio-forge/synths", get(forge_synths_list))
        .route(
            "/v1/audio-forge/synths/{model_id}/manifest",
            get(forge_synth_manifest),
        )
        .route(
            "/v1/audio-forge/synths/{model_id}/presets",
            get(forge_synth_presets),
        )
        .route(
            "/v1/audio-forge/projects/{id}/synths/morph",
            post(forge_synth_morph),
        )
        .route(
            "/v1/audio-forge/projects/{id}/synths/eval-dsp",
            post(forge_synth_eval_dsp),
        )
        .route("/v1/audio-forge/clap/scan", get(forge_clap_scan))
        .route("/v1/audio-forge/clap/inspect", post(forge_clap_inspect))
        .route("/v1/audio-forge/plugins/scan", get(forge_plugins_scan))
        .route(
            "/v1/audio-forge/plugins/inspect",
            post(forge_plugins_inspect),
        )
        .route("/v1/audio-forge/plugins/load", post(forge_plugins_load))
        .route("/v1/audio-forge/plugins/set", post(forge_plugins_set))
        .route("/v1/audio-forge/evolve", post(forge_evolve_instrument))
        .route("/v1/audio-forge/chimera", post(forge_chimera_breed))
        .route(
            "/v1/audio-forge/compare-reference",
            post(forge_compare_reference),
        )
        .route(
            "/v1/audio-forge/calibration",
            get(forge_calibration_history),
        )
        .route(
            "/v1/audio-forge/projects/{id}/events",
            get(forge_project_events),
        )
        .route("/ws/audio/{id}", get(crate::forge_ws::ws_audio_forge))
        .route("/v1/visual-forge/presets", get(visual_presets_list))
        .route("/v1/visual-forge/anatomy", get(visual_anatomy_list))
        .route("/v1/visual-forge/isf", get(visual_isf_list))
        .route("/v1/visual-forge/isf/transpile", post(visual_isf_transpile))
        .route(
            "/v1/visual-forge/projects/{id}/isf",
            post(visual_project_load_isf),
        )
        .route(
            "/v1/visual-forge/projects",
            get(visual_projects_list).post(visual_projects_create),
        )
        .route("/v1/visual-forge/projects/{id}", get(visual_project_get))
        .route(
            "/v1/visual-forge/projects/{id}/commands",
            post(visual_project_commands),
        )
        .route(
            "/v1/visual-forge/projects/{id}/eval-wgsl",
            post(visual_project_eval_wgsl),
        )
        .route(
            "/v1/visual-forge/projects/{id}/checkpoints",
            get(visual_checkpoints_list).post(visual_checkpoints_create),
        )
        .route(
            "/v1/visual-forge/projects/{id}/checkpoints/{chk_id}/rollback",
            post(visual_checkpoints_rollback),
        )
        .route(
            "/v1/visual-forge/projects/{id}/capture",
            post(visual_project_capture),
        )
        .route(
            "/v1/visual-forge/projects/{id}/render",
            post(visual_project_render),
        )
        .route(
            "/v1/visual-forge/projects/{id}/evolve",
            post(visual_project_evolve),
        )
        .route("/v1/visual-forge/io/status", get(visual_io_status))
        .route("/v1/visual-forge/io/midi", get(visual_io_midi))
        .route("/v1/visual-forge/io/osc", post(visual_io_osc_send))
        .route("/v1/visual-forge/io/dmx", post(visual_io_dmx_send))
        .route(
            "/v1/visual-forge/projects/{id}/sync-lights",
            post(visual_project_sync_lights),
        )
        .route(
            "/v1/visual-forge/projects/{id}/events",
            get(visual_project_events),
        )
        .route(
            "/v1/visual-forge/projects/{id}/shader-bundle",
            get(visual_project_shader_bundle_route),
        )
        .route(
            "/v1/visual-forge/projects/{id}/audio",
            get(visual_project_audio_stream),
        )
        .route("/ws/visual/{id}", get(crate::visual_ws::ws_visual_forge))
        .route("/v1/video-forge/loras", get(vf_loras_list))
        .route("/v1/video-forge/loras/inspect", post(vf_lora_inspect))
        .route("/v1/video-forge/loras/export", post(vf_lora_export))
        .route("/v1/video-forge/loras/compose", post(vf_lora_compose))
        .route("/v1/video-forge/timeline/plan", post(vf_timeline_plan))
        .route("/v1/video-forge/audio-envelope", post(vf_audio_envelope))
        .route("/v1/video-forge/mask-profile", post(vf_mask_profile))
        .route("/v1/video-forge/autoprompt", post(vf_autoprompt))
        .route(
            "/v1/video-forge/projects",
            get(vf_projects_list).post(vf_projects_create),
        )
        .route("/v1/video-forge/projects/{id}", get(vf_project_get))
        .route(
            "/v1/video-forge/projects/{id}/autoprompt",
            post(vf_project_autoprompt),
        )
        .route(
            "/v1/video-forge/projects/{id}/reroll",
            post(vf_project_reroll),
        )
        .route(
            "/v1/video-forge/projects/{id}/render",
            post(vf_project_render),
        )
        .route(
            "/v1/video-forge/projects/{id}/publish-review",
            post(vf_project_publish_review),
        )
        .route(
            "/v1/video-forge/projects/{id}/checkpoints",
            get(vf_checkpoints_list).post(vf_checkpoints_create),
        )
        .route(
            "/v1/video-forge/projects/{id}/checkpoints/{chk_id}/rollback",
            post(vf_checkpoint_rollback),
        )
        .route("/v1/reviews/events", get(reviews_events))
        .route("/v1/reviews/{id}", get(reviews_get).delete(reviews_delete))
        .route("/v1/reviews/{id}/decide", post(reviews_decide))
        .route(
            "/v1/reviews/{id}/items/{index}/content",
            get(reviews_item_content),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            require_auth,
        ))
        .layer(DefaultBodyLimit::max(DEFAULT_JSON_BODY_LIMIT))
        .with_state(state)
}

/// Normalize a remote caller's library reference (`library:{job_id}[#n]` or bare safe `job_id`),
/// rejecting bare host filesystem paths (`G1` remote media gate).
pub(crate) fn canonical_remote_library_ref(
    raw: &str,
    library_root: &std::path::Path,
) -> Result<String, String> {
    let (_, job_id) = resolve_remote_library_ref(raw, library_root)?;
    if let Some((_, idx)) = imaginarium_core::library::parse_library_ref(raw) {
        if idx > 0 {
            return Ok(format!("library:{job_id}#{idx}"));
        }
    }
    Ok(format!("library:{job_id}"))
}

/// Validate ISF source over network/HTTP/WS: allow built-in ISF preset IDs, inline `/*{...}*/`
/// ISF source strings, or simple filenames confined inside `{data_home}/visual-forge/isf/`.
pub(crate) fn validate_remote_isf_source(
    state: &AppState,
    source_or_path: &str,
) -> Result<String, String> {
    let trimmed = source_or_path.trim();
    if trimmed.is_empty() {
        return Err("ISF shader source cannot be empty".into());
    }
    if trimmed.starts_with("/*") {
        return Ok(source_or_path.to_string());
    }
    if imaginarium_core::visual_list_isf_shaders()
        .iter()
        .any(|b| b.id == trimmed)
    {
        return Ok(trimmed.to_string());
    }
    let p = std::path::Path::new(trimmed);
    if p.is_absolute()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(
            "remote callers must supply a built-in ISF ID, inline /*{...}*/ ISF source, or a shader name in visual-forge/isf/ (host paths are not accepted)"
                .into(),
        );
    }
    let isf_root = state.cfg.data_home.join("visual-forge").join("isf");
    let candidate = isf_root.join(p);
    let canon_root = std::fs::canonicalize(&isf_root)
        .map_err(|_| format!("unknown built-in ISF preset '{trimmed}'"))?;
    let canon_file = std::fs::canonicalize(&candidate)
        .map_err(|_| format!("ISF shader '{trimmed}' not found"))?;
    if !canon_file.starts_with(&canon_root) {
        return Err("ISF shader path escaped visual-forge/isf confinement".into());
    }
    Ok(canon_file.to_string_lossy().into_owned())
}

/// Validate `VisualCommand` list arriving over HTTP or WebSocket against `G1` local-path leaks.
pub(crate) fn validate_remote_visual_commands(
    state: &AppState,
    commands: &[imaginarium_core::visual_core::VisualCommand],
) -> Result<(), String> {
    use imaginarium_core::visual_core::{LayerSource, VisualCommand};
    let lib_root = state.cfg.library_dir();
    for cmd in commands {
        match cmd {
            VisualCommand::LinkAudio {
                audio_source: Some(src),
                ..
            } if !src.trim().is_empty() => {
                let _ = resolve_remote_library_ref(src, &lib_root)?;
            }
            VisualCommand::LoadIsfShader { isf_path, .. } => {
                let _ = validate_remote_isf_source(state, isf_path)?;
            }
            VisualCommand::UpsertLayer { layer } => {
                if let LayerSource::IsfShader { ref isf_path, .. } = layer.source {
                    let _ = validate_remote_isf_source(state, isf_path)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Validate `AudioCommand` list arriving over HTTP or WebSocket:
/// - Rejects external `RegisterSample` (arbitrary `SampleAsset.file_path` injection).
/// - Requires `TokenScope::Admin` + confined plugin root for `SoundSource::ClapPlugin`.
/// - Confines `SfzInstrument`, `SoundFont`, `wavetable_pro`, `syx:`, and `FxSlot.asset_path`
///   to canonical project/library directories.
pub(crate) fn validate_remote_audio_commands(
    state: &AppState,
    project_id: &str,
    commands: &[imaginarium_core::audio_core::AudioCommand],
    scope: TokenScope,
) -> Result<(), String> {
    use imaginarium_core::audio_core::{AudioCommand, SoundSource};
    let store = imaginarium_core::open_forge_store(&state.cfg).map_err(|e| e.to_string())?;
    let project_dir = store.project_dir(project_id).map_err(|e| e.to_string())?;

    for cmd in commands {
        match cmd {
            AudioCommand::RegisterSample { .. } => {
                return Err(
                    "RegisterSample is reserved for internal sample-forge ingest/upload/bounce; use /samples/ingest or /samples/upload-mic"
                        .into(),
                );
            }
            AudioCommand::CreateTrack { source, .. } => match source {
                SoundSource::ClapPlugin { plugin_path, .. } => {
                    if !scope.allows(TokenScope::Admin) {
                        return Err(
                            "loading external CLAP/VST3 plugins requires admin token scope".into(),
                        );
                    }
                    imaginarium_core::audio_clap::validate_confined_plugin_path(
                        std::path::Path::new(plugin_path),
                        &[],
                    )
                    .map_err(|e| e.to_string())?;
                }
                SoundSource::SfzInstrument { sfz_path, .. } => {
                    imaginarium_core::validate_confined_audio_asset_path(&project_dir, sfz_path)
                        .map_err(|e| e.to_string())?;
                }
                SoundSource::SoundFont { sf2_path, .. } => {
                    imaginarium_core::validate_confined_audio_asset_path(&project_dir, sf2_path)
                        .map_err(|e| e.to_string())?;
                }
                SoundSource::NativeSynth {
                    model_id,
                    preset: Some(preset_str),
                    ..
                } => {
                    if model_id.eq_ignore_ascii_case("sfz_sampler") {
                        imaginarium_core::validate_confined_audio_asset_path(
                            &project_dir,
                            preset_str,
                        )
                        .map_err(|e| e.to_string())?;
                    } else if let Some(syx_rel) = preset_str.strip_prefix("syx:") {
                        imaginarium_core::validate_confined_audio_asset_path(&project_dir, syx_rel)
                            .map_err(|e| e.to_string())?;
                    } else if model_id.eq_ignore_ascii_case("wavetable_pro")
                        && (preset_str.contains('/')
                            || preset_str.contains('\\')
                            || preset_str.ends_with(".wav"))
                    {
                        imaginarium_core::validate_confined_audio_asset_path(
                            &project_dir,
                            preset_str,
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
                _ => {}
            },
            AudioCommand::UpsertTrackFx { slot, .. } | AudioCommand::UpsertMasterFx { slot } => {
                if let Some(ref ap) = slot.asset_path {
                    if !ap.trim().is_empty() {
                        imaginarium_core::validate_confined_audio_asset_path(&project_dir, ap)
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn default_error_type_for_status(status: StatusCode) -> &'static str {
    match status {
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => "invalid_mode",
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
        StatusCode::TOO_MANY_REQUESTS => "rate_limit",
        StatusCode::SERVICE_UNAVAILABLE => "missing_credential",
        StatusCode::BAD_GATEWAY | StatusCode::GATEWAY_TIMEOUT => "upstream",
        _ => "internal",
    }
}

fn err_response(status: StatusCode, msg: impl ToString) -> Response {
    err_response_typed(status, default_error_type_for_status(status), msg)
}

fn err_response_typed(
    status: StatusCode,
    error_type: &'static str,
    msg: impl ToString,
) -> Response {
    (
        status,
        Json(json!({
            "ok": false,
            "error": msg.to_string(),
            "error_type": error_type,
        })),
    )
        .into_response()
}

fn client_err(e: imaginarium_core::Error) -> Response {
    use imaginarium_core::Error as E;
    let status = match e {
        E::RateLimit { retry_after_s } => {
            return crate::auth::rate_limit_response(retry_after_s);
        }
        E::InvalidMode(_) | E::SpendLimit(_) => StatusCode::BAD_REQUEST,
        E::MissingCredential(_) | E::Config(_) => StatusCode::SERVICE_UNAVAILABLE,
        E::Forbidden(_) => StatusCode::FORBIDDEN,
        E::JobNotFound(_) | E::AssetNotFound(_) => StatusCode::NOT_FOUND,
        _ => StatusCode::BAD_GATEWAY,
    };
    let error_type = e.error_type_slug();
    err_response_typed(status, error_type, e)
}
