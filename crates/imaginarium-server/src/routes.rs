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

fn err_response(status: StatusCode, msg: impl ToString) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": msg.to_string() })),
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
        E::JobNotFound(_) => StatusCode::NOT_FOUND,
        _ => StatusCode::BAD_GATEWAY,
    };
    err_response(status, e)
}

#[derive(Debug, Deserialize, Default)]
struct ModelsQuery {
    license_tier: Option<String>,
}

async fn models(State(state): State<AppState>, Query(q): Query<ModelsQuery>) -> Response {
    let tier = match q
        .license_tier
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        Some(s) => match imaginarium_core::LicenseTier::parse(s) {
            Ok(t) => Some(t),
            Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
        },
        None => None,
    };
    let mut doc = imaginarium_core::client::models_table_json_filtered(tier);
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("providers".into(), json!(state.client.provider_statuses()));
        obj.insert(
            "blender".into(),
            json!(imaginarium_core::blender::probe_status(&state.cfg)),
        );
        obj.insert(
            "svg".into(),
            json!(imaginarium_core::detect_svg_renderer(&state.cfg)),
        );
        obj.insert(
            "video_qa".into(),
            json!(imaginarium_core::detect_video_qa_capability(&state.cfg)),
        );
    }
    Json(doc).into_response()
}

#[derive(Debug, Deserialize)]
struct EstimateBody {
    kind: String,
    model: Option<String>,
    n: Option<u32>,
    duration: Option<u32>,
    chars: Option<usize>,
    /// Video only: 480p | 720p | 1080p. Omitted → 720p (studio/config default).
    resolution: Option<String>,
}

async fn estimate_handler(Json(body): Json<EstimateBody>) -> Response {
    let mid = match parse_model_selector(body.model.as_deref()) {
        Ok(Some(m)) => m,
        Ok(None) if body.kind == "video" => ModelId::Video15,
        Ok(None) if body.kind == "music" => ModelId::MinimaxMusic3,
        Ok(None) if body.kind == "sfx" => ModelId::StableAudio3SmallSfx,
        Ok(None) if body.kind == "audio" || body.kind == "speech" => ModelId::Gemini38FlashTts,
        Ok(None) => ModelId::Image,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let est = match body.kind.as_str() {
        "video" => {
            estimate::estimate_video(mid, body.duration.unwrap_or(8), body.resolution.as_deref())
        }
        "music" => estimate::estimate_open_audio(
            mid,
            f64::from(body.duration.unwrap_or(180)),
            body.n.unwrap_or(1),
        ),
        "sfx" => estimate::estimate_open_audio(
            mid,
            f64::from(body.duration.unwrap_or(5)),
            body.n.unwrap_or(1),
        ),
        "audio" | "speech" => estimate::estimate_speech(
            mid,
            body.chars.or(body.n.map(|v| v as usize)).unwrap_or(500),
        ),
        _ => estimate::estimate_image_with_resolution(
            mid,
            body.n.unwrap_or(1),
            body.resolution.as_deref(),
        ),
    };
    Json(est).into_response()
}

#[derive(Debug, Deserialize)]
struct ImageGenBody {
    prompt: String,
    model: Option<String>,
    n: Option<u32>,
    aspect_ratio: Option<String>,
    resolution: Option<String>,
    /// Image 2.0 only: `low` | `medium`.
    quality: Option<String>,
    /// Nano Banana 3 only: `auto` | `transparent`.
    background: Option<String>,
    /// Nano Banana 3 only: `minimal` | `medium` | `high`.
    thinking_level: Option<String>,
    /// Grounding with Google Search.
    #[serde(default)]
    google_search: bool,
    /// Multi-turn continuation (`job_id` / `library:{job_id}` or raw Google interaction id).
    #[serde(alias = "previous_interaction_id")]
    continue_job: Option<String>,
    /// Output format: `png` (default) or `svg` (Nano Banana 3 `svg_layering`).
    output_format: Option<String>,
}

async fn image_gen(State(state): State<AppState>, Json(body): Json<ImageGenBody>) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m.unwrap_or(ModelId::Image),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let quality = match parse_optional_image_quality(body.quality.as_deref()) {
        Ok(q) => q,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let background = match parse_optional_image_background(body.background.as_deref()) {
        Ok(b) => b,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let thinking_level = match parse_optional_thinking_level(body.thinking_level.as_deref()) {
        Ok(t) => t,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let output_format = match parse_optional_image_output_format(body.output_format.as_deref()) {
        Ok(f) => f,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let n = body.n.unwrap_or(1);
    let has_prev = body
        .continue_job
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if let Err(e) = validate_image(
        model,
        false,
        body.aspect_ratio.as_deref(),
        body.resolution.as_deref(),
        quality,
        n,
        0,
    ) {
        return err_response(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) = validate_image_extras(
        model,
        background,
        thinking_level,
        body.google_search,
        has_prev,
    ) {
        return err_response(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) =
        validate_image_power_options(model, output_format, false, body.google_search, has_prev)
    {
        return err_response(StatusCode::BAD_REQUEST, e);
    }
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match state
        .client
        .image_generate(
            ImageGenerateRequest {
                prompt: body.prompt,
                model,
                n,
                aspect_ratio: body.aspect_ratio,
                resolution: body.resolution,
                quality,
                response_format: ResponseFormat::Url,
                background,
                thinking_level,
                google_search: body.google_search,
                previous_interaction_id: body.continue_job,
                output_format,
            },
            &state.library,
            Some(&jobs),
        )
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct ImageEditBody {
    prompt: String,
    images: Vec<String>,
    /// Optional binary PNG mask (`library:{job_id}`, data URL, or URL — Nano Banana 3 only).
    mask: Option<String>,
    model: Option<String>,
    n: Option<u32>,
    aspect_ratio: Option<String>,
    resolution: Option<String>,
    /// Image 2.0 only: `low` | `medium`.
    quality: Option<String>,
    /// Nano Banana 3 only: `auto` | `transparent`.
    background: Option<String>,
    /// Nano Banana 3 only: `minimal` | `medium` | `high`.
    thinking_level: Option<String>,
    /// Grounding with Google Search.
    #[serde(default)]
    google_search: bool,
    /// Multi-turn continuation (`job_id` / `library:{job_id}` or raw Google interaction id).
    #[serde(alias = "previous_interaction_id")]
    continue_job: Option<String>,
    /// Output format: `png` (default) or `svg` (Nano Banana 3 `svg_layering`).
    output_format: Option<String>,
}

async fn image_edit(State(state): State<AppState>, Json(body): Json<ImageEditBody>) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m.unwrap_or(ModelId::Image),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let quality = match parse_optional_image_quality(body.quality.as_deref()) {
        Ok(q) => q,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let background = match parse_optional_image_background(body.background.as_deref()) {
        Ok(b) => b,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let thinking_level = match parse_optional_thinking_level(body.thinking_level.as_deref()) {
        Ok(t) => t,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let output_format = match parse_optional_image_output_format(body.output_format.as_deref()) {
        Ok(f) => f,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let n = body.n.unwrap_or(1);
    let has_prev = body
        .continue_job
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let has_mask = body
        .mask
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if let Err(e) = validate_image(
        model,
        true,
        body.aspect_ratio.as_deref(),
        body.resolution.as_deref(),
        quality,
        n,
        body.images.len(),
    ) {
        return err_response(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) = validate_image_extras(
        model,
        background,
        thinking_level,
        body.google_search,
        has_prev,
    ) {
        return err_response(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) =
        validate_image_power_options(model, output_format, has_mask, body.google_search, has_prev)
    {
        return err_response(StatusCode::BAD_REQUEST, e);
    }
    let lib_root = state.cfg.library_dir();
    let refs: Vec<MediaRef> = match body
        .images
        .iter()
        .map(|s| media_from_node_input(s, &lib_root))
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(r) => r,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let mask_ref = match body
        .mask
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| media_from_node_input(s, &lib_root))
        .transpose()
    {
        Ok(m) => m,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match state
        .client
        .image_edit(
            ImageEditRequest {
                prompt: body.prompt,
                model,
                images: refs,
                mask: mask_ref,
                n,
                aspect_ratio: body.aspect_ratio,
                resolution: body.resolution,
                quality,
                response_format: ResponseFormat::Url,
                background,
                thinking_level,
                google_search: body.google_search,
                previous_interaction_id: body.continue_job,
                output_format,
            },
            &state.library,
            Some(&jobs),
        )
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct ImageDecomposeBody {
    image: String,
    prompt: Option<String>,
    model: Option<String>,
    resolution: Option<String>,
    thinking_level: Option<String>,
}

async fn image_decompose(
    State(state): State<AppState>,
    Json(body): Json<ImageDecomposeBody>,
) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m.unwrap_or(ModelId::GeminiNanoBanana3),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let thinking_level = match parse_optional_thinking_level(body.thinking_level.as_deref()) {
        Ok(t) => t,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let lib_root = state.cfg.library_dir();
    let img_ref = match media_from_node_input(&body.image, &lib_root) {
        Ok(r) => r,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match state
        .client
        .image_decompose(
            ImageDecomposeRequest {
                image: img_ref,
                prompt: body.prompt,
                model,
                resolution: body.resolution,
                thinking_level,
            },
            &state.library,
            Some(&jobs),
        )
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct ImageUpscaleBody {
    image: String,
    model: Option<String>,
    resolution: Option<String>,
    gcs_uri: Option<String>,
}

async fn image_upscale(
    State(state): State<AppState>,
    Json(body): Json<ImageUpscaleBody>,
) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m.unwrap_or(ModelId::GeminiNanoBanana3),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let lib_root = state.cfg.library_dir();
    let img_ref = match media_from_node_input(&body.image, &lib_root) {
        Ok(r) => r,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match state
        .client
        .image_upscale(
            ImageUpscaleRequest {
                image: img_ref,
                model,
                resolution: body.resolution.unwrap_or_else(|| "4k".into()),
                gcs_uri: body.gcs_uri,
            },
            &state.library,
            Some(&jobs),
        )
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct VideoKeyframeBody {
    image: String,
    timestamp_s: f64,
}

#[derive(Debug, Deserialize)]
struct VideoGenBody {
    prompt: Option<String>,
    model: Option<String>,
    image: Option<String>,
    /// Video 1.5 closing frame pin (`last_frame`).
    last_frame: Option<String>,
    /// Video 1.5 mid-video keyframe anchors (max 4, 0 < timestamp_s < duration).
    keyframes: Option<Vec<VideoKeyframeBody>>,
    reference_images: Option<Vec<String>>,
    /// Reference video clips (MiniMax H3 Ref2VA, max 3).
    reference_videos: Option<Vec<String>>,
    /// Video 1.5 preset voice_ids OR MiniMax H3 audio clips (library:{job_id} / URL / data:). Max 3.
    reference_audios: Option<Vec<String>>,
    /// Shorthand for a single `reference_audios` entry (MCP parity).
    voice_id: Option<String>,
    /// Alias for `voice_id`.
    voice: Option<String>,
    duration: Option<u32>,
    aspect_ratio: Option<String>,
    resolution: Option<String>,
    /// Optional reproducible random seed (MiniMax H3).
    seed: Option<u64>,
    /// Optional transcription guidance for `minimax-h3-lipsync` (default true).
    enable_transcription: Option<bool>,
    /// Optional Visual Forge Mk2 5-pass ControlBridge conditioning modality (`canny|edges|depth|flow|pose|inpaint`).
    control_type: Option<String>,
    /// Control video reference (`library:{job_id}` pointing to Visual Forge `edges`/`depth`/`flow` pass).
    control_reference: Option<String>,
    /// Optional source video (`beauty.mp4`) for V2V restyle/inpaint.
    source_reference: Option<String>,
    /// Optional mask image or `beauty_alpha.webm` temporal mask video.
    mask_reference: Option<String>,
    /// Optional conditioning strength (`0.0..=2.0`, default `1.0`).
    control_context_scale: Option<f32>,
    /// Optional beat-pinned `timeline_guides` (`[{frame_index, upload_index}]`, max 8 entries, `vLLM-Omni` MiniMax H3).
    #[serde(default)]
    timeline_guides: Vec<imaginarium_core::TimelineGuide>,
    /// When true, return after submit without polling.
    no_wait: Option<bool>,
}

async fn video_gen(State(state): State<AppState>, Json(body): Json<VideoGenBody>) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    // "auto" / absent -> None -> auto-select by modality (not user-forced).
    let explicit = model.is_some();
    let lib_root = state.cfg.library_dir();
    let refs = match body
        .reference_images
        .unwrap_or_default()
        .iter()
        .map(|s| media_from_node_input(s, &lib_root))
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(r) => r,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let image = match body
        .image
        .as_deref()
        .map(|s| media_from_node_input(s, &lib_root))
        .transpose()
    {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let last_frame = match body
        .last_frame
        .as_deref()
        .map(|s| media_from_node_input(s, &lib_root))
        .transpose()
    {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let keyframes = match body
        .keyframes
        .unwrap_or_default()
        .into_iter()
        .map(|kf| {
            media_from_node_input(&kf.image, &lib_root).map(|img| VideoKeyframe {
                image: img,
                timestamp_s: kf.timestamp_s,
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let ref_videos = match body
        .reference_videos
        .unwrap_or_default()
        .iter()
        .map(|s| media_from_node_input(s, &lib_root))
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let raw_audios = match body.reference_audios {
        Some(v) if !v.is_empty() => v,
        _ => match body.voice_id.or(body.voice) {
            Some(one) => vec![one],
            None => Vec::new(),
        },
    };
    let reference_audios = match raw_audios
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| audio_from_node_input(s, &lib_root))
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let control = match (
        body.control_type.as_deref(),
        body.control_reference.as_deref(),
    ) {
        (Some(ct), Some(cr)) => {
            let control_type = match imaginarium_core::ControlType::parse(ct) {
                Ok(t) => t,
                Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
            };
            let control_reference = match media_from_node_input(cr, &lib_root) {
                Ok(m) => m,
                Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
            };
            let source_reference = match body
                .source_reference
                .as_deref()
                .map(|s| media_from_node_input(s, &lib_root))
                .transpose()
            {
                Ok(v) => v,
                Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
            };
            let mask_reference = match body
                .mask_reference
                .as_deref()
                .map(|s| media_from_node_input(s, &lib_root))
                .transpose()
            {
                Ok(v) => v,
                Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
            };
            Some(imaginarium_core::ControlConditioning {
                control_type,
                control_reference,
                source_reference,
                mask_reference,
                control_context_scale: body.control_context_scale,
            })
        }
        (None, None) => None,
        _ => {
            return err_response(
                StatusCode::BAD_REQUEST,
                "control_type and control_reference must be provided together",
            )
        }
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match state
        .client
        .video_generate(
            VideoGenerateRequest {
                prompt: body.prompt,
                model,
                explicit_model: explicit,
                image,
                last_frame,
                keyframes,
                reference_images: refs,
                reference_videos: ref_videos,
                reference_audios,
                duration: body.duration,
                aspect_ratio: body.aspect_ratio,
                resolution: body.resolution,
                seed: body.seed,
                enable_transcription: body.enable_transcription,
                control,
                timeline_guides: body.timeline_guides,
            },
            &state.library,
            Some(&jobs),
            !body.no_wait.unwrap_or(false),
        )
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct VideoEditBody {
    prompt: String,
    video: String,
    model: Option<String>,
    control_type: Option<String>,
    control_reference: Option<String>,
    mask_reference: Option<String>,
    control_context_scale: Option<f32>,
    no_wait: Option<bool>,
}

async fn video_edit(State(state): State<AppState>, Json(body): Json<VideoEditBody>) -> Response {
    let model = match body.model.as_deref() {
        Some(m) => match ModelId::parse(m) {
            Ok(m) => Some(m),
            Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
        },
        None => None,
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let lib_root = state.cfg.library_dir();
    let video = match media_from_node_input(&body.video, &lib_root) {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let control = match body.control_type.as_deref() {
        Some(ct) => {
            let control_type = match imaginarium_core::ControlType::parse(ct) {
                Ok(t) => t,
                Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
            };
            let control_reference = match body.control_reference.as_deref() {
                Some(cr) => match media_from_node_input(cr, &lib_root) {
                    Ok(m) => m,
                    Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
                },
                None => video.clone(),
            };
            let mask_reference = match body
                .mask_reference
                .as_deref()
                .map(|s| media_from_node_input(s, &lib_root))
                .transpose()
            {
                Ok(v) => v,
                Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
            };
            Some(imaginarium_core::ControlConditioning {
                control_type,
                control_reference,
                source_reference: Some(video.clone()),
                mask_reference,
                control_context_scale: body.control_context_scale,
            })
        }
        None => None,
    };
    match state
        .client
        .video_edit(
            VideoEditRequest {
                prompt: body.prompt,
                video,
                model,
                control,
            },
            &state.library,
            Some(&jobs),
            !body.no_wait.unwrap_or(false),
        )
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct VideoExtendBody {
    prompt: String,
    video: String,
    duration: Option<u32>,
    model: Option<String>,
    no_wait: Option<bool>,
}

async fn video_extend(
    State(state): State<AppState>,
    Json(body): Json<VideoExtendBody>,
) -> Response {
    let model = match body.model.as_deref() {
        Some(m) => match ModelId::parse(m) {
            Ok(m) => Some(m),
            Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
        },
        None => None,
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let video = match media_from_node_input(&body.video, &state.cfg.library_dir()) {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    match state
        .client
        .video_extend(
            VideoExtendRequest {
                prompt: body.prompt,
                video,
                duration: body.duration,
                model,
            },
            &state.library,
            Some(&jobs),
            !body.no_wait.unwrap_or(false),
        )
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct AudioAnalyzeBody {
    /// Library job id or `library:{job_id}` reference.
    #[serde(alias = "job_id", alias = "audio")]
    source: String,
    #[serde(default)]
    min_shot_s: Option<f64>,
    #[serde(default)]
    max_shot_s: Option<f64>,
    #[serde(default)]
    include_beats: Option<bool>,
    /// Enable Stage-2 Gemini Native-Audio Musical Director + Stage-3 phrase-locked
    /// lip-sync block fusion (uses `[google] api_key`, ~$0.02–$0.05/song).
    #[serde(default)]
    semantic: Option<bool>,
    /// Optional Gemini model override (default `gemini-4-neon`; also `gemini-3.8-flash`, etc.).
    #[serde(default)]
    model: Option<String>,
    /// Optional reference lyrics text for verbatim line spelling & stanza locking.
    #[serde(default)]
    lyrics: Option<String>,
    /// Optional visual/aesthetic direction hint (e.g. `"dark Nordic noir — prefer dip_black"`).
    #[serde(default)]
    style_context: Option<String>,
    /// Max unbroken lip-sync block duration in seconds (default 24.0s).
    #[serde(default)]
    lipsync_max_shot_s: Option<f64>,
}

fn resolve_remote_library_ref(
    raw: &str,
    library_root: &std::path::Path,
) -> Result<(std::path::PathBuf, String), String> {
    let (job_id, idx) = if let Some((id, i)) = imaginarium_core::library::parse_library_ref(raw) {
        (id, i)
    } else if imaginarium_core::library::is_safe_asset_id(raw.trim()) {
        (raw.trim().to_string(), 0)
    } else {
        return Err(
            "remote callers must supply a library:{job_id} or safe job_id (local paths are not accepted)"
                .into(),
        );
    };
    let path = imaginarium_core::library::resolve_job_asset(library_root, &job_id, idx)
        .ok_or_else(|| format!("library asset not found: {job_id}#{idx}"))?;
    Ok((path, job_id))
}

async fn audio_analyze(
    State(state): State<AppState>,
    identity: Option<axum::Extension<RequestAuth>>,
    Json(body): Json<AudioAnalyzeBody>,
) -> Response {
    let want_semantic = body.semantic.unwrap_or(false)
        || body.lyrics.as_deref().is_some_and(|s| !s.trim().is_empty())
        || body.model.as_deref().is_some_and(|s| !s.trim().is_empty());
    if want_semantic {
        let Some(axum::Extension(RequestAuth(id))) = identity else {
            return err_response(
                StatusCode::FORBIDDEN,
                "semantic audio analysis requires write scope (makes a Google Gemini API call)",
            );
        };
        if !id.scope.allows(TokenScope::Write) {
            return err_response(
                StatusCode::FORBIDDEN,
                "semantic audio analysis requires write scope (makes a Google Gemini API call)",
            );
        }
        if let (Some(lim), Some(key)) = (state.rate_limiter.as_ref(), id.rate_key()) {
            if let Err(imaginarium_core::Error::RateLimit { retry_after_s }) = lim.check(&key) {
                return crate::auth::rate_limit_response(retry_after_s);
            }
        }
    }
    let (path, _job_id) = match resolve_remote_library_ref(&body.source, &state.cfg.library_dir()) {
        Ok(v) => v,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let mut opts = imaginarium_core::audio_analysis::AudioAnalysisOptions::default();
    if let Some(v) = body.min_shot_s {
        opts.min_shot_s = v;
    }
    if let Some(v) = body.max_shot_s {
        opts.max_shot_s = v;
    }
    if let Some(v) = body.include_beats {
        opts.include_beats = v;
    }
    let sem_opts = want_semantic.then(|| imaginarium_core::SemanticAudioOptions {
        model: body.model.clone(),
        lyrics: body.lyrics.clone(),
        style_context: body.style_context.clone(),
        lipsync_max_shot_s: body.lipsync_max_shot_s,
    });
    let store = JobStore::open(&state.cfg.db_path()).ok();
    match imaginarium_core::analyze_audio_hybrid(
        &state.cfg,
        &path,
        &opts,
        sem_opts.as_ref(),
        store.as_ref(),
    )
    .await
    {
        Ok(analysis) => Json(analysis).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct AudioSliceBody {
    source: String,
    start_s: f64,
    duration_s: f64,
    format: Option<String>,
    note: Option<String>,
}

async fn audio_slice(State(state): State<AppState>, Json(body): Json<AudioSliceBody>) -> Response {
    let (path, source_job_id) =
        match resolve_remote_library_ref(&body.source, &state.cfg.library_dir()) {
            Ok(v) => v,
            Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
        };
    let format = match body.format.as_deref() {
        Some(f) => match imaginarium_core::audio_analysis::AudioSliceFormat::parse(f) {
            Ok(fmt) => fmt,
            Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
        },
        None => imaginarium_core::audio_analysis::AudioSliceFormat::Wav,
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let library = state.library.clone();
    let req = imaginarium_core::audio_analysis::AudioSliceRequest {
        start_s: body.start_s,
        duration_s: body.duration_s,
        format,
        note: body.note,
        source_job_id: Some(source_job_id),
    };
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::audio_analysis::slice_audio_to_library(&path, &req, &library, &jobs)
    })
    .await;
    match res {
        Ok(Ok(job)) => Json(job).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct SpeechGenBody {
    #[serde(alias = "input")]
    text: String,
    model: Option<String>,
    #[serde(alias = "voice_id")]
    voice: Option<String>,
    style: Option<String>,
    language: Option<String>,
    #[serde(alias = "format")]
    output_format: Option<String>,
}

async fn audio_speech(State(state): State<AppState>, Json(body): Json<SpeechGenBody>) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m.unwrap_or(ModelId::Gemini38FlashTts),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let req = imaginarium_core::SpeechGenerateRequest {
        text: body.text,
        model,
        voice: body.voice,
        style: body.style,
        language: body.language,
        output_format: body.output_format,
    };
    match state
        .client
        .speech_generate(req, &state.library, Some(&jobs))
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct MusicGenBody {
    #[serde(alias = "prompt", alias = "caption")]
    style: String,
    lyrics: Option<String>,
    model: Option<String>,
    #[serde(default)]
    instrumental: bool,
    #[serde(alias = "duration")]
    duration_s: Option<f64>,
    bpm: Option<u32>,
    #[serde(alias = "key")]
    key_scale: Option<String>,
    time_signature: Option<String>,
    #[serde(alias = "language")]
    vocal_language: Option<String>,
    n: Option<u32>,
    seed: Option<u64>,
    steps: Option<u32>,
    thinking: Option<bool>,
    reference_audio: Option<String>,
    #[serde(alias = "previous_interaction_id")]
    continue_job: Option<String>,
    init_noise_level: Option<f32>,
    repaint_start_s: Option<f64>,
    repaint_end_s: Option<f64>,
    #[serde(alias = "format")]
    output_format: Option<String>,
}

async fn audio_music(State(state): State<AppState>, Json(body): Json<MusicGenBody>) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m.unwrap_or(ModelId::MinimaxMusic3),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let reference_audio = match body.reference_audio.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            match resolve_remote_library_ref(raw, &state.cfg.library_dir()) {
                Ok((p, _)) => Some(MediaRef::Path {
                    path: p.display().to_string(),
                }),
                Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
            }
        }
        _ => None,
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let req = imaginarium_core::MusicGenerateRequest {
        model,
        style: body.style,
        lyrics: body.lyrics,
        instrumental: body.instrumental,
        duration_s: body.duration_s,
        bpm: body.bpm,
        key_scale: body.key_scale,
        time_signature: body.time_signature,
        vocal_language: body.vocal_language,
        n: body.n.unwrap_or(1),
        seed: body.seed,
        steps: body.steps,
        thinking: body.thinking,
        reference_audio,
        continue_job: body.continue_job,
        init_noise_level: body.init_noise_level,
        repaint_start_s: body.repaint_start_s,
        repaint_end_s: body.repaint_end_s,
        output_format: body.output_format,
    };
    match state
        .client
        .music_generate(req, &state.library, Some(&jobs))
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct SfxGenBody {
    prompt: String,
    negative_prompt: Option<String>,
    model: Option<String>,
    #[serde(alias = "duration")]
    duration_s: Option<f64>,
    steps: Option<u32>,
    cfg_scale: Option<f32>,
    n: Option<u32>,
    seed: Option<u64>,
    init_audio: Option<String>,
    init_noise_level: Option<f32>,
    inpaint_start_s: Option<f64>,
    inpaint_end_s: Option<f64>,
}

async fn audio_sfx(State(state): State<AppState>, Json(body): Json<SfxGenBody>) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m.unwrap_or(ModelId::StableAudio3SmallSfx),
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let init_audio = match body.init_audio.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            match resolve_remote_library_ref(raw, &state.cfg.library_dir()) {
                Ok((p, _)) => Some(MediaRef::Path {
                    path: p.display().to_string(),
                }),
                Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
            }
        }
        _ => None,
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let req = imaginarium_core::SfxGenerateRequest {
        model,
        prompt: body.prompt,
        negative_prompt: body.negative_prompt,
        duration_s: body.duration_s.unwrap_or(5.0),
        steps: body.steps,
        cfg_scale: body.cfg_scale,
        n: body.n.unwrap_or(1),
        seed: body.seed,
        init_audio,
        init_noise_level: body.init_noise_level,
        inpaint_start_s: body.inpaint_start_s,
        inpaint_end_s: body.inpaint_end_s,
    };
    match state
        .client
        .sfx_generate(req, &state.library, Some(&jobs))
        .await
    {
        Ok(r) => Json(r).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct ExtractFrameBody {
    /// Library job id or `library:{job_id}` reference.
    video: String,
    /// `"last"` (default) | `"first"` | `"timestamp"`.
    #[serde(default)]
    position: Option<String>,
    /// Seconds into the video (implies `position="timestamp"` when provided).
    #[serde(default)]
    timestamp_s: Option<f64>,
    #[serde(default)]
    note: Option<String>,
}

async fn video_extract_frame(
    State(state): State<AppState>,
    Json(body): Json<ExtractFrameBody>,
) -> Response {
    let (path, job_id) = match resolve_remote_library_ref(&body.video, &state.cfg.library_dir()) {
        Ok(v) => v,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let position = match (body.position.as_deref().map(str::trim), body.timestamp_s) {
        (Some("first"), _) => imaginarium_core::craft_video::FramePosition::First,
        (Some("last"), None) | (None, None) => imaginarium_core::craft_video::FramePosition::Last,
        (Some("timestamp") | None, Some(t)) => {
            imaginarium_core::craft_video::FramePosition::Timestamp(t)
        }
        (Some("timestamp"), None) => {
            return err_response(
                StatusCode::BAD_REQUEST,
                "timestamp_s required when position=timestamp",
            );
        }
        (Some(other), _) => {
            return err_response(
                StatusCode::BAD_REQUEST,
                format!("invalid position {other:?} (use first, last, or timestamp)"),
            );
        }
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let library = state.library.clone();
    let note = body.note;
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::craft_video::extract_frame(
            &library,
            &jobs,
            &path,
            position,
            note.as_deref(),
            Some(&job_id),
        )
    })
    .await;
    match res {
        Ok(Ok(job)) => Json(job).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn video_qa_handler(
    State(state): State<AppState>,
    identity: Option<axum::Extension<RequestAuth>>,
    Json(body): Json<imaginarium_core::VideoQaRequest>,
) -> Response {
    let want_vlm = body.always_run_vlm
        || body
            .escalate_vlm
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || state
            .cfg
            .video_qa
            .escalate_vlm_model
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    if want_vlm {
        let Some(axum::Extension(RequestAuth(id))) = identity else {
            return err_response(
                StatusCode::FORBIDDEN,
                "video QA with VLM escalation requires write scope (makes a Google Gemini API call)",
            );
        };
        if !id.scope.allows(TokenScope::Write) {
            return err_response(
                StatusCode::FORBIDDEN,
                "video QA with VLM escalation requires write scope (makes a Google Gemini API call)",
            );
        }
        if let (Some(lim), Some(key)) = (state.rate_limiter.as_ref(), id.rate_key()) {
            if let Err(imaginarium_core::Error::RateLimit { retry_after_s }) = lim.check(&key) {
                return crate::auth::rate_limit_response(retry_after_s);
            }
        }
    }
    let (vid_path, _vid_id) =
        match resolve_remote_library_ref(&body.video, &state.cfg.library_dir()) {
            Ok(v) => v,
            Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
        };
    let ref_path = match body.reference_video.as_deref() {
        Some(r) if !r.trim().is_empty() => {
            match resolve_remote_library_ref(r, &state.cfg.library_dir()) {
                Ok((p, _)) => Some(p),
                Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
            }
        }
        _ => None,
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match imaginarium_core::run_video_qa(
        &state.cfg,
        &vid_path,
        ref_path.as_deref(),
        &body,
        Some(&jobs),
    )
    .await
    {
        Ok(report) => Json(json!({ "ok": true, "report": report })).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    limit: Option<usize>,
}

async fn jobs_list(State(state): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match jobs.list_recent(q.limit.unwrap_or(imaginarium_core::jobs::JOB_LIST_DEFAULT)) {
        Ok(items) => Json(items).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn jobs_get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let job = match jobs.get(&JobId(id.clone())) {
        Ok(Some(j)) => j,
        Ok(None) => return err_response(StatusCode::NOT_FOUND, format!("job not found: {id}")),
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    // Local MCP already polls via video_status_once. HTTP GET (and the MCP
    // proxy that just GETs this route) used to return the stale DB row, so
    // no_wait video never completed over the fat-node path.
    let should_poll = job.upstream_request_id.is_some()
        && matches!(
            job.mode,
            JobMode::VideoGenerate | JobMode::VideoEdit | JobMode::VideoExtend
        )
        && !matches!(
            job.status,
            JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
        );
    if !should_poll {
        return Json(job).into_response();
    }
    match state
        .client
        .video_status_once(&job.job_id, &state.library, &jobs)
        .await
    {
        Ok(j) => Json(j).into_response(),
        Err(e) => {
            // Keep the last known row — a transient poll error must not hide
            // a job the caller already paid for.
            tracing::warn!(job_id = %id, "jobs_get poll failed, returning last row: {e}");
            Json(job).into_response()
        }
    }
}

async fn jobs_wait(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let job_id = JobId(id.clone());
    // Unknown id -> 404; an already-terminal job (e.g. a synchronous image job with
    // no upstream video to poll) -> return it as-is rather than a 502.
    match jobs.get(&job_id) {
        Ok(None) => return err_response(StatusCode::NOT_FOUND, format!("job not found: {id}")),
        Ok(Some(j))
            if matches!(
                j.status,
                JobStatus::Done | JobStatus::Failed | JobStatus::Expired | JobStatus::Cancelled
            ) =>
        {
            return Json(j).into_response();
        }
        // A craft job is advanced by the local render task, not xAI — its DB
        // row IS the truth; return it and let the caller poll.
        Ok(Some(j)) if matches!(j.mode, JobMode::CraftExport) => {
            return Json(j).into_response();
        }
        Ok(Some(_)) => {}
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state
        .client
        .video_wait(&job_id, &state.library, &jobs)
        .await
    {
        Ok(j) => Json(j).into_response(),
        Err(e) => {
            let status = if matches!(e, imaginarium_core::error::Error::JobNotFound(_)) {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_GATEWAY
            };
            err_response(status, e)
        }
    }
}

#[derive(Debug, Deserialize)]
struct ContentQuery {
    /// Asset index within the job (n>1 image batches) — default 0, the
    /// historic first-file behavior.
    i: Option<u32>,
}

async fn library_content(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ContentQuery>,
) -> Response {
    // id is a job/asset id; reject anything that could traverse the library root.
    if !imaginarium_core::library::is_safe_asset_id(&id) {
        return err_response(StatusCode::BAD_REQUEST, "invalid asset id");
    }
    let root = state.cfg.library_dir();
    match job_content_path(&root, &id, q.i.unwrap_or(0)) {
        Some(path) => {
            let ct = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| imaginarium_core::library::mime_for_ext(&e.to_ascii_lowercase()))
                .unwrap_or("application/octet-stream");
            stream_file(&path, ct).await
        }
        None => err_response(StatusCode::NOT_FOUND, "asset not found"),
    }
}

fn attach_safe_media_headers(headers: &mut HeaderMap, content_type: &str) {
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    if content_type.eq_ignore_ascii_case("image/svg+xml")
        || content_type.eq_ignore_ascii_case("application/octet-stream")
    {
        headers.insert(
            "content-security-policy",
            HeaderValue::from_static(
                "default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; sandbox",
            ),
        );
    }
}

/// Stream a library file in chunks. Never slurp the whole asset into RAM.
async fn stream_file(path: &std::path::Path, content_type: &'static str) -> Response {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let mut res = Response::new(Body::from_stream(tokio_util::io::ReaderStream::new(file)));
    *res.status_mut() = StatusCode::OK;
    res.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    attach_safe_media_headers(res.headers_mut(), content_type);
    if let Ok(len) = HeaderValue::from_str(&meta.len().to_string()) {
        res.headers_mut().insert(CONTENT_LENGTH, len);
    }
    res
}

/// Serve (or lazily build) the 480px poster for a job's first asset.
async fn library_thumb(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if !imaginarium_core::library::is_safe_asset_id(&id) {
        return err_response(StatusCode::BAD_REQUEST, "invalid asset id");
    }
    let root = state.cfg.library_dir();
    let Some(media) = job_content_path(&root, &id, 0) else {
        return err_response(StatusCode::NOT_FOUND, "asset not found");
    };
    let Some(dir) = media.parent().map(|p| p.to_path_buf()) else {
        return err_response(StatusCode::NOT_FOUND, "asset not found");
    };
    let thumb = dir.join("thumb.jpg");
    let missing = std::fs::metadata(&thumb)
        .map(|m| m.len() == 0)
        .unwrap_or(true);
    if missing {
        // Lazy backfill — covers assets that predate eager thumbs and any
        // import where the eager pass missed.
        let (m, t) = (media.clone(), thumb.clone());
        let built = tokio::task::spawn_blocking(move || {
            imaginarium_core::craft_video::generate_thumb(&m, &t)
        })
        .await;
        match built {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return err_response(StatusCode::NOT_FOUND, format!("no thumbnail: {e}")),
            Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }
    match tokio::fs::read(&thumb).await {
        Ok(bytes) => (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, "image/jpeg")],
            bytes,
        )
            .into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Deserialize)]
struct LibraryImportBody {
    /// data URL or raw base64
    data: String,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    source_job_id: Option<String>,
}

async fn library_import(
    State(state): State<AppState>,
    Json(body): Json<LibraryImportBody>,
) -> Response {
    if imaginarium_core::library::estimate_b64_decoded_len(&body.data)
        > imaginarium_core::library::IMPORT_MAX_BYTES
    {
        return err_response(StatusCode::PAYLOAD_TOO_LARGE, "max 40MB import");
    }
    let (bytes, ext) = match imaginarium_core::library::decode_data_url_or_b64(&body.data) {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    if bytes.len() > imaginarium_core::library::IMPORT_MAX_BYTES {
        return err_response(StatusCode::PAYLOAD_TOO_LARGE, "max 40MB import");
    }
    let filename = body.filename.unwrap_or_else(|| format!("import.{ext}"));
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match state.library.import_bytes(
        &jobs,
        &bytes,
        &filename,
        body.note.as_deref(),
        body.source_job_id.as_deref(),
        None,
    ) {
        Ok(r) => Json(r).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Deserialize)]
struct CraftQuery {
    /// `?no_wait=true` returns a pending craft job immediately; poll it with
    /// `GET /v1/jobs/{id}` (or `/wait`) like any other job. Default = block
    /// until the render lands (the historic behavior).
    no_wait: Option<bool>,
}

async fn craft_video_render(
    State(state): State<AppState>,
    Query(q): Query<CraftQuery>,
    Json(body): Json<imaginarium_core::craft_video::VideoTimeline>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let lib_root = state.cfg.library_dir();
    let library = state.library.clone();

    if q.no_wait.unwrap_or(false) {
        let job_id = JobId::new();
        let pending = JobResult::pending(
            job_id.clone(),
            JobMode::CraftExport,
            "local-craft",
            body.note.clone(),
        );
        if let Err(e) = jobs.upsert_result(&pending) {
            return err_response(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        let db_path = state.cfg.db_path();
        tokio::spawn(async move {
            let jid = job_id.clone();
            let rendered = tokio::task::spawn_blocking(move || {
                imaginarium_core::craft_video::render_timeline(
                    &library,
                    &jobs,
                    &lib_root,
                    &body,
                    Some(jid),
                )
            })
            .await;
            // Success finalizes inside render_timeline (import under job_id);
            // every failure path must flip the row to failed — a craft job
            // must never sit pending forever.
            let err_msg = match rendered {
                Ok(Ok(_)) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(e) => Some(format!("render task panicked: {e}")),
            };
            if let Some(msg) = err_msg {
                tracing::warn!(job = %job_id, err = %msg, "async craft render failed");
                if let Ok(store) = JobStore::open(&db_path) {
                    let failed = JobResult::failure(
                        job_id,
                        JobMode::CraftExport,
                        "local-craft",
                        "craft",
                        msg,
                    );
                    let _ = store.upsert_result(&failed);
                }
            }
        });
        return Json(pending).into_response();
    }

    // Synchronous path — ffmpeg is blocking, run off the async worker.
    let result = tokio::task::spawn_blocking(move || {
        imaginarium_core::craft_video::render_timeline(&library, &jobs, &lib_root, &body, None)
    })
    .await;
    match result {
        Ok(Ok(job)) => Json(job).into_response(),
        Ok(Err(e)) => err_response(StatusCode::BAD_REQUEST, e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn craft_blender_presets(State(state): State<AppState>) -> impl IntoResponse {
    Json(imaginarium_core::blender::probe_status(&state.cfg))
}

async fn craft_blender_render(
    State(state): State<AppState>,
    Query(q): Query<CraftQuery>,
    Json(body): Json<imaginarium_core::blender::BlenderRenderRequest>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let library = state.library.clone();
    let cfg = (*state.cfg).clone();

    if q.no_wait.unwrap_or(false) {
        let job_id = JobId::new();
        let pending = JobResult::pending(
            job_id.clone(),
            JobMode::CraftExport,
            "local-blender",
            body.note
                .clone()
                .or_else(|| Some(format!("blender {}", body.preset.as_str()))),
        );
        if let Err(e) = jobs.upsert_result(&pending) {
            return err_response(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        let db_path = state.cfg.db_path();
        tokio::spawn(async move {
            let jid = job_id.clone();
            let rendered = tokio::task::spawn_blocking(move || {
                imaginarium_core::blender::render_to_library(
                    &cfg,
                    &library,
                    &jobs,
                    &body,
                    Some(jid),
                )
            })
            .await;
            let err_msg = match rendered {
                Ok(Ok(_)) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(e) => Some(format!("blender task panicked: {e}")),
            };
            if let Some(msg) = err_msg {
                tracing::warn!(job = %job_id, err = %msg, "async blender render failed");
                if let Ok(store) = JobStore::open(&db_path) {
                    let failed = JobResult::failure(
                        job_id,
                        JobMode::CraftExport,
                        "local-blender",
                        "blender",
                        msg,
                    );
                    let _ = store.upsert_result(&failed);
                }
            }
        });
        return Json(pending).into_response();
    }

    let result = tokio::task::spawn_blocking(move || {
        imaginarium_core::blender::render_to_library(&cfg, &library, &jobs, &body, None)
    })
    .await;
    match result {
        Ok(Ok(job)) => Json(job).into_response(),
        Ok(Err(e)) => err_response(StatusCode::BAD_REQUEST, e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn craft_svg_presets(State(state): State<AppState>) -> impl IntoResponse {
    Json(imaginarium_core::detect_svg_renderer(&state.cfg))
}

async fn craft_svg_render(
    State(state): State<AppState>,
    Json(body): Json<imaginarium_core::SvgRenderRequest>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match imaginarium_core::render_svg_to_library(&state.cfg, body, &state.library, &jobs).await {
        Ok(job) => Json(job).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct TokenCreateBody {
    label: String,
    scope: Option<String>,
}

async fn tokens_list(State(state): State<AppState>) -> Response {
    let store = state.tokens.lock().await;
    match store.list() {
        Ok(list) => {
            // Redact hashes — serialize public fields only.
            let pub_list: Vec<Value> = list
                .into_iter()
                .map(|t| {
                    json!({
                        "id": t.id,
                        "label": t.label,
                        "scope": t.scope,
                        "created_at": t.created_at,
                    })
                })
                .collect();
            Json(json!({ "tokens": pub_list })).into_response()
        }
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn tokens_create(
    State(state): State<AppState>,
    Json(body): Json<TokenCreateBody>,
) -> Response {
    let scope = match TokenScope::parse(body.scope.as_deref().unwrap_or("write")) {
        Ok(s) => s,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let store = state.tokens.lock().await;
    match store.mint(&body.label, scope) {
        Ok(m) => Json(m).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn tokens_revoke(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = state.tokens.lock().await;
    match store.revoke(&id) {
        Ok(true) => Json(json!({ "ok": true, "revoked": id })).into_response(),
        Ok(false) => err_response(StatusCode::NOT_FOUND, "token not found"),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ── Screening Room (/v1/reviews*) ──────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ReviewsListQuery {
    limit: Option<usize>,
}

async fn reviews_list(
    State(state): State<AppState>,
    Query(q): Query<ReviewsListQuery>,
) -> Response {
    let store = match imaginarium_core::reviews::ReviewStore::open(&state.cfg.db_path()) {
        Ok(s) => s,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match store.list_recent(q.limit.unwrap_or(30)) {
        Ok(list) => {
            let redacted: Vec<_> = list
                .into_iter()
                .map(imaginarium_core::reviews::redact_for_client)
                .collect();
            Json(json!({ "ok": true, "reviews": redacted })).into_response()
        }
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn reviews_create(
    State(state): State<AppState>,
    Json(mut body): Json<imaginarium_core::reviews::CreateReviewRequest>,
) -> Response {
    let lib_root = state.cfg.library_dir();
    for item in &mut body.items {
        if let Some(ref src) = item.source {
            if !src.trim().is_empty() {
                match canonical_remote_library_ref(src, &lib_root) {
                    Ok(canon_ref) => item.source = Some(canon_ref),
                    Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
                }
            }
        }
    }
    let store = match imaginarium_core::reviews::ReviewStore::open(&state.cfg.db_path()) {
        Ok(s) => s,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match store.create(body, &lib_root) {
        Ok(rec) => {
            let review_id = rec.review_id.clone();
            let screening_path = format!("/#/screening/{review_id}");
            let _ = state.review_tx.send(format!("created:{review_id}"));
            Json(json!({
                "ok": true,
                "review_id": review_id,
                "screening_path": screening_path,
                "review": imaginarium_core::reviews::redact_for_client(rec),
            }))
            .into_response()
        }
        Err(e) => client_err(e),
    }
}

async fn reviews_get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = match imaginarium_core::reviews::ReviewStore::open(&state.cfg.db_path()) {
        Ok(s) => s,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match store.get(&id) {
        Ok(Some(rec)) => Json(json!({
            "ok": true,
            "review": imaginarium_core::reviews::redact_for_client(rec),
        }))
        .into_response(),
        Ok(None) => err_response(StatusCode::NOT_FOUND, format!("review not found: {id}")),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn reviews_delete(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = match imaginarium_core::reviews::ReviewStore::open(&state.cfg.db_path()) {
        Ok(s) => s,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match store.delete(&id) {
        Ok(true) => {
            let _ = state.review_tx.send(format!("deleted:{id}"));
            Json(json!({ "ok": true, "deleted": id })).into_response()
        }
        Ok(false) => err_response(StatusCode::NOT_FOUND, format!("review not found: {id}")),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Deserialize)]
struct ReviewDecideBody {
    verdict: String,
    #[serde(default)]
    selected_ids: Vec<String>,
    #[serde(default)]
    saved_shader_ids: Vec<String>,
    #[serde(default)]
    timeline_notes: Vec<imaginarium_core::reviews::TimelineNote>,
    #[serde(default)]
    note: Option<String>,
}

async fn reviews_decide(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ReviewDecideBody>,
) -> Response {
    let verdict = match imaginarium_core::reviews::ReviewStatus::parse_verdict(&body.verdict) {
        Ok(v) => v,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let store = match imaginarium_core::reviews::ReviewStore::open(&state.cfg.db_path()) {
        Ok(s) => s,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match store.decide_with_details(
        &id,
        verdict,
        body.selected_ids,
        body.saved_shader_ids,
        body.timeline_notes,
        body.note,
    ) {
        Ok(rec) => {
            let _ = state.review_tx.send(format!("decided:{id}"));
            Json(json!({
                "ok": true,
                "review": imaginarium_core::reviews::redact_for_client(rec),
            }))
            .into_response()
        }
        Err(e) => client_err(e),
    }
}

async fn reviews_item_content(
    State(state): State<AppState>,
    Path((id, index)): Path<(String, usize)>,
    headers: HeaderMap,
) -> Response {
    let store = match imaginarium_core::reviews::ReviewStore::open(&state.cfg.db_path()) {
        Ok(s) => s,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let rec = match store.get(&id) {
        Ok(Some(r)) => r,
        Ok(None) => return err_response(StatusCode::NOT_FOUND, format!("review not found: {id}")),
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let Some(item) = rec.items.get(index) else {
        return err_response(StatusCode::NOT_FOUND, "review item index out of range");
    };
    let Some(ref path_str) = item.file_path else {
        return err_response(StatusCode::NOT_FOUND, "review item has no media file");
    };
    let path = std::path::Path::new(path_str);
    let ct = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| imaginarium_core::library::mime_for_ext(&e.to_ascii_lowercase()))
        .unwrap_or("application/octet-stream");
    let range = headers.get(RANGE).and_then(|v| v.to_str().ok());
    stream_file_range(path, ct, range).await
}

/// Stream a local file with optional HTTP `Range: bytes=start-end` (206 Partial Content)
/// so audio and video scrubbing works smoothly in LAN browsers.
async fn stream_file_range(
    path: &std::path::Path,
    content_type: &'static str,
    range_header: Option<&str>,
) -> Response {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(e) => return err_response(StatusCode::NOT_FOUND, e),
    };
    let total = meta.len();
    if let Some(range_str) = range_header {
        if let Some((start, end)) = parse_byte_range(range_str, total) {
            let len = end - start + 1;
            let mut file = match tokio::fs::File::open(path).await {
                Ok(f) => f,
                Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            if let Err(e) = file.seek(std::io::SeekFrom::Start(start)).await {
                return err_response(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            let limited = file.take(len);
            let mut res = Response::new(Body::from_stream(tokio_util::io::ReaderStream::new(
                limited,
            )));
            *res.status_mut() = StatusCode::PARTIAL_CONTENT;
            res.headers_mut()
                .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
            attach_safe_media_headers(res.headers_mut(), content_type);
            res.headers_mut()
                .insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(v) = HeaderValue::from_str(&len.to_string()) {
                res.headers_mut().insert(CONTENT_LENGTH, v);
            }
            if let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
                res.headers_mut().insert(CONTENT_RANGE, v);
            }
            return res;
        }
    }
    let mut res = stream_file(path, content_type).await;
    res.headers_mut()
        .insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    res
}

fn parse_byte_range(header: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;
    if start_s.is_empty() {
        let suffix: u64 = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = start_s.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end_s.is_empty() {
        total - 1
    } else {
        end_s.parse::<u64>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

async fn reviews_events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let rx = state.review_tx.subscribe();
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Ok(msg) => Some((Ok(Event::default().event("review").data(msg)), rx)),
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                Some((Ok(Event::default().event("review").data("changed")), rx))
            }
            Err(tokio::sync::broadcast::error::RecvError::Closed) => None,
        }
    });
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("ping"),
    )
}

// end routes

// ── Audio Forge (/v1/audio-forge/*) ─────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ForgeProjectCreateBody {
    name: String,
    #[serde(default = "default_forge_bpm")]
    bpm: f64,
    #[serde(default)]
    key_hint: Option<String>,
    #[serde(default)]
    seed: Option<u64>,
}

fn default_forge_bpm() -> f64 {
    128.0
}

#[derive(Debug, Deserialize)]
struct ForgeCommandsBody {
    #[serde(default)]
    actor: imaginarium_core::audio_core::Actor,
    commands: Vec<imaginarium_core::audio_core::AudioCommand>,
}

#[derive(Debug, Deserialize)]
struct ForgeCheckpointCreateBody {
    label: String,
}

#[derive(Debug, Deserialize)]
struct ForgeRenderBody {
    #[serde(default)]
    start_beat: f64,
    #[serde(default = "default_forge_end_beat")]
    end_beat: f64,
    #[serde(default)]
    render_stems: bool,
    #[serde(default)]
    analyze: bool,
    #[serde(default)]
    spectrogram: bool,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ForgeAnalyzeBody {
    #[serde(default)]
    start_beat: f64,
    #[serde(default = "default_forge_end_beat")]
    end_beat: f64,
    #[serde(default)]
    spectrogram: bool,
}

#[derive(Debug, Deserialize)]
struct ForgeAnalyzeSourceBody {
    source: String,
    #[serde(default)]
    spectrogram: bool,
}

#[derive(Debug, Deserialize)]
struct ForgeAuditionBody {
    track_id: String,
    #[serde(default)]
    phrase: serde_json::Value,
    #[serde(default)]
    param_overrides: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    save_to_library: bool,
    #[serde(default)]
    spectrogram: bool,
}

fn default_forge_end_beat() -> f64 {
    16.0
}

#[derive(Debug, Deserialize)]
struct ForgeEventsQuery {
    #[serde(default)]
    unread_only: bool,
    #[serde(default)]
    mark_read: bool,
}

async fn forge_projects_list(State(state): State<AppState>) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.list_projects() {
        Ok(projects) => Json(json!({ "ok": true, "projects": projects })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_projects_create(
    State(state): State<AppState>,
    Json(body): Json<ForgeProjectCreateBody>,
) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.create_project(&body.name, body.bpm, body.key_hint, body.seed) {
        Ok(project) => Json(json!({ "ok": true, "project": project })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn forge_project_get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.load_project(&id) {
        Ok(project) => Json(json!({ "ok": true, "project": project })).into_response(),
        Err(e) => err_response(StatusCode::NOT_FOUND, e.to_string()),
    }
}

async fn forge_project_commands(
    State(state): State<AppState>,
    Path(id): Path<String>,
    identity: Option<axum::Extension<RequestAuth>>,
    Json(body): Json<ForgeCommandsBody>,
) -> Response {
    let scope = identity
        .map(|axum::Extension(a)| a.0.scope)
        .unwrap_or(TokenScope::Write);
    if let Err(msg) = validate_remote_audio_commands(&state, &id, &body.commands, scope) {
        return err_response(StatusCode::BAD_REQUEST, msg);
    }
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    let actor_label = match body.actor {
        imaginarium_core::audio_core::Actor::Human => "human",
        imaginarium_core::audio_core::Actor::Agent => "agent",
    };
    match store.apply_commands(&id, body.actor, body.commands) {
        Ok((project, outcomes)) => {
            crate::forge_ws::broadcast_forge_project_delta(
                &state,
                &id,
                actor_label,
                &project,
                json!(outcomes),
            );
            Json(json!({
                "ok": true,
                "outcomes": outcomes,
                "project": project,
            }))
            .into_response()
        }
        Err(e) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn forge_checkpoints_list(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.list_checkpoints(&id) {
        Ok(checkpoints) => Json(json!({ "ok": true, "checkpoints": checkpoints })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn forge_checkpoints_create(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeCheckpointCreateBody>,
) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.create_checkpoint(&id, &body.label) {
        Ok(meta) => Json(json!({ "ok": true, "checkpoint": meta })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn forge_checkpoint_rollback(
    State(state): State<AppState>,
    Path((id, chk_id)): Path<(String, String)>,
) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.rollback_checkpoint(&id, &chk_id) {
        Ok(project) => {
            crate::forge_ws::broadcast_forge_project_delta(
                &state,
                &id,
                "rollback",
                &project,
                json!([]),
            );
            Json(json!({ "ok": true, "project": project })).into_response()
        }
        Err(e) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn forge_project_render(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeRenderBody>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let opts = imaginarium_core::audio_core::RenderOptions {
        start_beat: body.start_beat,
        end_beat: body.end_beat,
        render_stems: body.render_stems,
    };
    let include_analysis = body.analyze;
    let include_spectrogram = body.spectrogram;
    let note = body.note;
    let pid_for_ws = id.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::render_project_to_library_with_analysis(
            &cfg,
            &id,
            &opts,
            note.as_deref(),
            include_analysis,
            include_spectrogram,
            &library,
            &jobs,
        )
    })
    .await;
    match res {
        Ok(Ok(report)) => {
            crate::forge_ws::broadcast_forge_frame(
                &state,
                &pid_for_ws,
                json!({
                    "type": "telemetry",
                    "project_id": pid_for_ws,
                    "telemetry": report.telemetry,
                    "render": report,
                }),
            );
            Json(json!({ "ok": true, "render": report })).into_response()
        }
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_project_analyze(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeAnalyzeBody>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::analyze_project_to_library(
            &cfg,
            &id,
            body.start_beat,
            body.end_beat,
            body.spectrogram,
            &library,
            &jobs,
        )
    })
    .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "analysis": report })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_analyze_source(
    State(state): State<AppState>,
    Json(body): Json<ForgeAnalyzeSourceBody>,
) -> Response {
    let canon_source = match canonical_remote_library_ref(&body.source, &state.cfg.library_dir()) {
        Ok(s) => s,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::analyze_audio_source_to_library(
            &cfg,
            &canon_source,
            body.spectrogram,
            &library,
            &jobs,
        )
    })
    .await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "analysis": report })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_project_audition(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeAuditionBody>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let phrase = match imaginarium_core::parse_audition_phrase_value(&body.phrase) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let req = imaginarium_core::audio_analyze::AuditionRequest {
        phrase,
        param_overrides: body.param_overrides,
        seed: body.seed,
        include_wav: body.save_to_library,
        include_spectrogram: body.spectrogram,
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let track_id = body.track_id;
    let save = body.save_to_library;
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::audition_track_to_library(
            &cfg, &id, &track_id, &req, save, &library, &jobs,
        )
    })
    .await;
    match res {
        Ok(Ok(aud)) => Json(json!({ "ok": true, "audition": aud })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_project_events(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ForgeEventsQuery>,
) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.read_events(&id, q.unread_only, q.mark_read) {
        Ok(events) => Json(json!({ "ok": true, "events": events })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct ForgeSampleIngestBody {
    sample_id: String,
    source: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    auto_trim_mic: bool,
}

#[derive(Debug, Deserialize)]
struct ForgeSampleUploadMicBody {
    sample_id: String,
    /// Base64 or `data:audio/...;base64,...` encoded WAV/WebM/OGG/M4A audio bytes.
    audio_b64: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default = "default_true_flag")]
    auto_trim_mic: bool,
}

fn default_true_flag() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ForgeSampleRecipeBody {
    ops: Vec<imaginarium_core::audio_sample_forge::SampleOp>,
    #[serde(default)]
    replace: bool,
}

#[derive(Debug, Deserialize)]
struct ForgeSampleSliceBody {
    #[serde(default = "default_slice_sens")]
    sensitivity: f32,
    #[serde(default = "default_slice_min_ms")]
    min_slice_ms: f32,
    #[serde(default)]
    choke_group: Option<u8>,
    #[serde(default)]
    target_bpm: Option<f64>,
    #[serde(default)]
    create_kit_track_id: Option<String>,
}

fn default_slice_sens() -> f32 {
    0.5
}
fn default_slice_min_ms() -> f32 {
    60.0
}

#[derive(Debug, Deserialize)]
struct ForgeSamplePitchToMidiBody {
    #[serde(default = "default_hum_pat")]
    pattern_id: String,
    #[serde(default)]
    bpm: f64,
    #[serde(default = "default_hum_subdiv")]
    quantize_subdivision: u8,
    #[serde(default = "default_hum_min_ms")]
    min_note_ms: f32,
    #[serde(default = "default_hum_min_conf")]
    min_confidence: f32,
    #[serde(default)]
    preserve_microtiming: bool,
    #[serde(default)]
    scale_root_midi: Option<u8>,
    #[serde(default)]
    scale_kind: Option<imaginarium_core::audio_sample_forge::ScaleKind>,
}

fn default_hum_pat() -> String {
    "hum_melody".to_string()
}
fn default_hum_subdiv() -> u8 {
    4
}
fn default_hum_min_ms() -> f32 {
    70.0
}
fn default_hum_min_conf() -> f32 {
    0.25
}

#[derive(Debug, Deserialize)]
struct ForgeSampleBounceBody {
    sample_id: String,
    #[serde(default)]
    source_tracks: Vec<String>,
    #[serde(default)]
    start_beat: f64,
    #[serde(default = "default_bounce_end")]
    end_beat: f64,
    #[serde(default)]
    create_sampler_track_id: Option<String>,
}

fn default_bounce_end() -> f64 {
    4.0
}

async fn forge_sample_ingest(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeSampleIngestBody>,
) -> Response {
    let canon_source = match canonical_remote_library_ref(&body.source, &state.cfg.library_dir()) {
        Ok(s) => s,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::ingest_sample_to_project(
            &cfg,
            &id,
            &body.sample_id,
            &canon_source,
            body.note.as_deref(),
            body.auto_trim_mic,
        )
    })
    .await;
    match res {
        Ok(Ok(rep)) => Json(json!({ "ok": true, "sample": rep })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_sample_upload_mic(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeSampleUploadMicBody>,
) -> Response {
    let (bytes, _) = match imaginarium_core::library::decode_data_url_or_b64(&body.audio_b64) {
        Ok(v) => v,
        Err(e) => return client_err(e),
    };
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::upload_mic_audio_to_project(
            &cfg,
            &id,
            &body.sample_id,
            &bytes,
            body.note.as_deref(),
            body.auto_trim_mic,
        )
    })
    .await;
    match res {
        Ok(Ok(rep)) => Json(json!({ "ok": true, "sample": rep })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_sample_inspect(
    State(state): State<AppState>,
    Path((id, sample_id)): Path<(String, String)>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::inspect_sample_in_project(&cfg, &id, &sample_id)
    })
    .await;
    match res {
        Ok(Ok(rep)) => Json(json!({ "ok": true, "sample": rep })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_sample_audio(
    State(state): State<AppState>,
    Path((id, sample_id)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    let project = match store.load_project(&id) {
        Ok(p) => p,
        Err(e) => return err_response(StatusCode::NOT_FOUND, e.to_string()),
    };
    let Some(asset) = project.sample_vault.get(&sample_id) else {
        return err_response(
            StatusCode::NOT_FOUND,
            format!("sample '{sample_id}' not found in project '{id}'"),
        );
    };
    let p = std::path::PathBuf::from(&asset.file_path);
    let proj_dir = match store.project_dir(&id) {
        Ok(dir) => dir,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let full = if p.is_absolute() { p } else { proj_dir.join(p) };
    let Ok(canon_full) = std::fs::canonicalize(&full) else {
        return err_response(StatusCode::NOT_FOUND, "sample audio file missing on disk");
    };
    let lib_dir = state.cfg.library_dir();
    let in_proj = std::fs::canonicalize(&proj_dir)
        .map(|cp| canon_full.starts_with(&cp))
        .unwrap_or(false);
    let in_lib = std::fs::canonicalize(&lib_dir)
        .map(|cl| canon_full.starts_with(&cl))
        .unwrap_or(false);
    if !in_proj && !in_lib {
        return err_response(
            StatusCode::FORBIDDEN,
            "sample audio path escaped project/library confinement",
        );
    }
    let full = canon_full;
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok());
    stream_file_range(&full, "audio/wav", range).await
}

async fn forge_sample_recipe(
    State(state): State<AppState>,
    Path((id, sample_id)): Path<(String, String)>,
    Json(body): Json<ForgeSampleRecipeBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::apply_sample_recipe_in_project(
            &cfg,
            &id,
            &sample_id,
            body.ops,
            body.replace,
        )
    })
    .await;
    match res {
        Ok(Ok(rep)) => Json(json!({ "ok": true, "sample": rep })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_sample_slice(
    State(state): State<AppState>,
    Path((id, sample_id)): Path<(String, String)>,
    Json(body): Json<ForgeSampleSliceBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::auto_slice_sample_in_project(
            &cfg,
            &id,
            &sample_id,
            body.sensitivity,
            body.min_slice_ms,
            body.choke_group,
            body.target_bpm,
            body.create_kit_track_id.as_deref(),
        )
    })
    .await;
    match res {
        Ok(Ok(sl)) => Json(json!({ "ok": true, "slice": sl })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_sample_pitch_to_midi(
    State(state): State<AppState>,
    Path((id, sample_id)): Path<(String, String)>,
    Json(body): Json<ForgeSamplePitchToMidiBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let opts = imaginarium_core::audio_sample_forge::HumToMidiOptions {
        bpm: body.bpm,
        quantize_subdivision: body.quantize_subdivision,
        min_note_ms: body.min_note_ms,
        min_confidence: body.min_confidence,
        preserve_microtiming: body.preserve_microtiming,
        scale_root_midi: body.scale_root_midi,
        scale_kind: body.scale_kind,
    };
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::pitch_to_midi_in_project(&cfg, &id, &sample_id, &body.pattern_id, &opts)
    })
    .await;
    match res {
        Ok(Ok(m)) => Json(json!({ "ok": true, "midi": m })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_sample_bounce(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeSampleBounceBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::bounce_tracks_to_sample_in_project(
            &cfg,
            &id,
            &body.sample_id,
            body.source_tracks,
            body.start_beat,
            body.end_beat,
            body.create_sampler_track_id.as_deref(),
        )
    })
    .await;
    match res {
        Ok(Ok(b)) => Json(json!({ "ok": true, "bounce": b })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct ForgeSynthMorphBody {
    track_id: String,
    preset_a: String,
    preset_b: String,
    #[serde(default = "default_morph_alpha")]
    alpha: f64,
}

fn default_morph_alpha() -> f64 {
    0.5
}

#[derive(Debug, Deserialize)]
struct ForgeSynthEvalDspBody {
    track_id: String,
    script: String,
    #[serde(default)]
    params: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    audition: bool,
}

async fn forge_synths_list() -> Response {
    Json(json!({
        "ok": true,
        "models": imaginarium_core::audio_synths::list_synth_models(),
    }))
    .into_response()
}

async fn forge_synth_manifest(Path(model_id): Path<String>) -> Response {
    match imaginarium_core::audio_synths::inspect_synth_manifest(&model_id) {
        Some(m) => Json(json!({ "ok": true, "manifest": m })).into_response(),
        None => err_response(
            StatusCode::NOT_FOUND,
            format!("unknown synth model '{model_id}'"),
        ),
    }
}

async fn forge_synth_presets(Path(model_id): Path<String>) -> Response {
    if model_id.eq_ignore_ascii_case("macro24") {
        Json(json!({
            "ok": true,
            "model_id": "macro24",
            "engines": imaginarium_core::audio_synths::MACRO_ENGINE_NAMES,
        }))
        .into_response()
    } else if model_id.eq_ignore_ascii_case("fm_6op") {
        Json(json!({
            "ok": true,
            "model_id": "fm_6op",
            "presets": imaginarium_core::audio_synths::FM6OP_PRESET_NAMES,
        }))
        .into_response()
    } else if model_id.eq_ignore_ascii_case("hyper_matrix") {
        Json(json!({
            "ok": true,
            "model_id": "hyper_matrix",
            "presets": imaginarium_core::audio_synths::HYPER_MATRIX_PRESETS,
        }))
        .into_response()
    } else if model_id.eq_ignore_ascii_case("chimera_splice") {
        Json(json!({
            "ok": true,
            "model_id": "chimera_splice",
            "presets": imaginarium_core::audio_synths::CHIMERA_PRESETS,
        }))
        .into_response()
    } else if model_id.eq_ignore_ascii_case("forge37") {
        Json(json!({
            "ok": true,
            "model_id": "forge37",
            "presets": imaginarium_core::audio_synths::list_forge37_presets(),
        }))
        .into_response()
    } else {
        err_response(
            StatusCode::NOT_FOUND,
            format!("no preset catalog for '{model_id}'"),
        )
    }
}

async fn forge_synth_morph(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeSynthMorphBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let tid = body.track_id.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::morph_forge37_into_track(
            &cfg,
            &id,
            &body.track_id,
            &body.preset_a,
            &body.preset_b,
            body.alpha,
        )
    })
    .await;
    match res {
        Ok(Ok(p)) => Json(json!({ "ok": true, "track_id": tid, "params": p })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_synth_eval_dsp(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ForgeSynthEvalDspBody>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::eval_live_dsp_on_track(
            &cfg,
            &id,
            &body.track_id,
            &body.script,
            body.params,
            body.audition,
            &library,
            &jobs,
        )
    })
    .await;
    match res {
        Ok(Ok(r)) => Json(json!({ "ok": true, "live_dsp": r })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ForgeClapScanQuery {
    #[serde(default)]
    dirs: Option<String>,
}

#[derive(Deserialize)]
struct ForgeClapInspectBody {
    plugin_path: String,
    plugin_id: String,
}

async fn forge_clap_scan(Query(q): Query<ForgeClapScanQuery>) -> Response {
    if q.dirs.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        return err_response(
            StatusCode::FORBIDDEN,
            "custom plugin scan directories (?dirs=) are not accepted over HTTP",
        );
    }
    let res = tokio::task::spawn_blocking(move || imaginarium_core::clap_scan_plugins(&[])).await;
    match res {
        Ok(report) => Json(json!({ "ok": true, "scan": report })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_clap_inspect(Json(body): Json<ForgeClapInspectBody>) -> Response {
    let path = std::path::PathBuf::from(body.plugin_path);
    let pid = body.plugin_id;
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::clap_inspect_plugin_params(&path, &pid)
    })
    .await;
    match res {
        Ok(Ok(info)) => Json(json!({ "ok": true, "plugin": info })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ForgePluginsScanQuery {
    #[serde(default)]
    dirs: Option<String>,
    #[serde(default)]
    format: Option<String>,
}

async fn forge_plugins_scan(Query(q): Query<ForgePluginsScanQuery>) -> Response {
    if q.dirs.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        return err_response(
            StatusCode::FORBIDDEN,
            "custom plugin scan directories (?dirs=) are not accepted over HTTP",
        );
    }
    let fmt_filter = match q.format.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("clap") => Some(imaginarium_core::audio_clap::PluginFormat::Clap),
        Some("vst3") => Some(imaginarium_core::audio_clap::PluginFormat::Vst3),
        _ => None,
    };
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::plugin_scan_external(&[], fmt_filter)
    })
    .await;
    match res {
        Ok(report) => Json(json!({ "ok": true, "scan": report })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ForgePluginsInspectBody {
    plugin_path: String,
    plugin_id: String,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_plugin_inspect_limit")]
    limit: usize,
}

fn default_plugin_inspect_limit() -> usize {
    40
}

async fn forge_plugins_inspect(Json(body): Json<ForgePluginsInspectBody>) -> Response {
    let path = std::path::PathBuf::from(body.plugin_path);
    let pid = body.plugin_id;
    let search = body.search;
    let offset = body.offset;
    let limit = body.limit;
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::plugin_inspect_external(&path, &pid, search.as_deref(), offset, limit)
    })
    .await;
    match res {
        Ok(Ok(info)) => Json(json!({ "ok": true, "plugin": info })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ForgePluginsLoadBody {
    project_id: String,
    track_id: String,
    #[serde(default)]
    name: Option<String>,
    plugin_path: String,
    plugin_id: String,
    #[serde(default)]
    state_b64: Option<String>,
    #[serde(default)]
    params: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    bus_id: Option<String>,
}

async fn forge_plugins_load(
    State(state): State<AppState>,
    Json(body): Json<ForgePluginsLoadBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::plugin_load_track(
            &cfg,
            &body.project_id,
            &body.track_id,
            body.name.as_deref(),
            &body.plugin_path,
            &body.plugin_id,
            body.state_b64,
            body.params,
            body.bus_id,
        )
    })
    .await;
    match res {
        Ok(Ok(project)) => Json(json!({
            "ok": true,
            "project_id": project.id,
            "asset_provenance": project.collect_asset_provenance(),
        }))
        .into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ForgePluginsSetBody {
    project_id: String,
    track_id: String,
    #[serde(default)]
    params: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    state_b64: Option<String>,
}

async fn forge_plugins_set(
    State(state): State<AppState>,
    Json(body): Json<ForgePluginsSetBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::plugin_set_params(
            &cfg,
            &body.project_id,
            &body.track_id,
            &body.params,
            body.state_b64.as_deref(),
        )
    })
    .await;
    match res {
        Ok(Ok(project)) => Json(json!({
            "ok": true,
            "project_id": project.id,
        }))
        .into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ForgeEvolveBody {
    #[serde(flatten)]
    req: imaginarium_core::audio_synths::EvolveRequest,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    mount_track_id: Option<String>,
}

async fn forge_evolve_instrument(
    State(state): State<AppState>,
    Json(body): Json<ForgeEvolveBody>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let pid_for_ws = body.project_id.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::evolve_instrument_to_library(
            &cfg,
            &body.req,
            body.project_id.as_deref(),
            body.mount_track_id.as_deref(),
            &library,
            &jobs,
        )
    })
    .await;
    match res {
        Ok(Ok(ev)) => {
            if let Some(pid) = pid_for_ws {
                if ev.mounted_track_id.is_some() {
                    if let Ok(store) = imaginarium_core::open_forge_store(&state.cfg) {
                        if let Ok(proj) = store.load_project(&pid) {
                            crate::forge_ws::broadcast_forge_project_delta(
                                &state,
                                &pid,
                                "agent",
                                &proj,
                                json!([]),
                            );
                        }
                    }
                }
            }
            Json(json!({ "ok": true, "evolve": ev })).into_response()
        }
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct ForgeChimeraBody {
    #[serde(flatten)]
    req: imaginarium_core::ForgeChimeraBreedRequest,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    mount_track_id: Option<String>,
}

fn validate_remote_chimera_donor(raw: &str, lib_root: &std::path::Path) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("synth:") {
        return Ok(trimmed.to_string());
    }
    canonical_remote_library_ref(trimmed, lib_root)
}

async fn forge_chimera_breed(
    State(state): State<AppState>,
    Json(mut body): Json<ForgeChimeraBody>,
) -> Response {
    let lib_root = state.cfg.library_dir();
    for slot in [
        &mut body.req.transient_from,
        &mut body.req.pitch_from,
        &mut body.req.body_from,
        &mut body.req.overtones_from,
    ] {
        match validate_remote_chimera_donor(slot, &lib_root) {
            Ok(s) => *slot = s,
            Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
        }
    }
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let pid_for_ws = body.project_id.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::chimera_breed_to_library(
            &cfg,
            &body.req,
            body.project_id.as_deref(),
            body.mount_track_id.as_deref(),
            &library,
            &jobs,
        )
    })
    .await;
    match res {
        Ok(Ok(ch)) => {
            if let Some(pid) = pid_for_ws {
                if ch.mounted_track_id.is_some() {
                    if let Ok(store) = imaginarium_core::open_forge_store(&state.cfg) {
                        if let Ok(proj) = store.load_project(&pid) {
                            crate::forge_ws::broadcast_forge_project_delta(
                                &state,
                                &pid,
                                "agent",
                                &proj,
                                json!([]),
                            );
                        }
                    }
                }
            }
            Json(json!({ "ok": true, "chimera": ch })).into_response()
        }
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn forge_compare_reference(
    State(state): State<AppState>,
    Json(mut req): Json<imaginarium_core::ForgeCompareReferenceRequest>,
) -> Response {
    let lib_root = state.cfg.library_dir();
    req.seed_source = match canonical_remote_library_ref(&req.seed_source, &lib_root) {
        Ok(s) => s,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    req.reference_source = match canonical_remote_library_ref(&req.reference_source, &lib_root) {
        Ok(s) => s,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::compare_audio_reference_and_log(&cfg, &req, &library, &jobs)
    })
    .await;
    match res {
        Ok(Ok(rep)) => Json(json!({ "ok": true, "comparison": rep })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct CalibrationQuery {
    #[serde(default = "default_cal_limit")]
    limit: usize,
}
fn default_cal_limit() -> usize {
    20
}

async fn forge_calibration_history(
    State(state): State<AppState>,
    Query(q): Query<CalibrationQuery>,
) -> Response {
    match imaginarium_core::read_calibration_history(&state.cfg, q.limit) {
        Ok(h) => Json(json!({ "ok": true, "calibration": h })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ── Visual Forge Mk2 (/v1/visual-forge/*) ───────────────────────────────────

async fn visual_presets_list() -> Response {
    let presets = imaginarium_core::visual_list_presets();
    let anatomy = imaginarium_core::visual_list_anatomy_presets();
    let isf = imaginarium_core::visual_list_isf_shaders();
    Json(json!({ "ok": true, "presets": presets, "anatomy": anatomy, "isf": isf })).into_response()
}

async fn visual_anatomy_list() -> Response {
    let anatomy = imaginarium_core::visual_list_anatomy_presets();
    Json(json!({ "ok": true, "anatomy": anatomy })).into_response()
}

async fn visual_isf_list() -> Response {
    let isf = imaginarium_core::visual_list_isf_shaders();
    Json(json!({ "ok": true, "isf": isf })).into_response()
}

#[derive(Deserialize)]
struct VisualIsfTranspileBody {
    source: String,
}

async fn visual_isf_transpile(
    State(state): State<AppState>,
    Json(body): Json<VisualIsfTranspileBody>,
) -> Response {
    let safe_source = match validate_remote_isf_source(&state, &body.source) {
        Ok(s) => s,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let res =
        tokio::task::spawn_blocking(move || imaginarium_core::visual_transpile_isf(&safe_source))
            .await;
    match res {
        Ok(Ok(tr)) => Json(json!({ "ok": true, "transpile": tr })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct VisualLoadIsfBody {
    source: String,
    #[serde(default = "default_visual_layer_id")]
    layer_id: String,
    #[serde(default)]
    actor: Option<String>,
}

async fn visual_project_load_isf(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<VisualLoadIsfBody>,
) -> Response {
    let safe_source = match validate_remote_isf_source(&state, &body.source) {
        Ok(s) => s,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let actor = match body.actor.as_deref() {
        Some("human") => imaginarium_core::audio_core::Actor::Human,
        _ => imaginarium_core::audio_core::Actor::Agent,
    };
    let cfg = state.cfg.clone();
    let pid = id.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_load_isf_on_layer(&cfg, &pid, &body.layer_id, &safe_source, actor)
    })
    .await;
    match res {
        Ok(Ok(loaded)) => {
            if let Ok(proj) = imaginarium_core::visual_get_project(&state.cfg, &id) {
                let actor_str = match actor {
                    imaginarium_core::audio_core::Actor::Human => "human",
                    imaginarium_core::audio_core::Actor::Agent => "agent",
                };
                crate::visual_ws::broadcast_visual_project_delta(
                    &state,
                    &id,
                    actor_str,
                    &proj,
                    json!([{ "applied": true, "summary": format!("loaded ISF {}", loaded.source_ref) }]),
                );
            }
            Json(json!({ "ok": true, "isf": loaded })).into_response()
        }
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn visual_projects_list(State(state): State<AppState>) -> Response {
    match imaginarium_core::visual_list_projects(&state.cfg) {
        Ok(projects) => Json(json!({ "ok": true, "projects": projects })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn visual_projects_create(
    State(state): State<AppState>,
    Json(mut req): Json<imaginarium_core::VisualCreateProjectRequest>,
) -> Response {
    if let Some(ref src) = req.audio_source {
        if !src.trim().is_empty() {
            match canonical_remote_library_ref(src, &state.cfg.library_dir()) {
                Ok(canon) => req.audio_source = Some(canon),
                Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
            }
        }
    }
    match imaginarium_core::visual_create_project(&state.cfg, &req) {
        Ok(project) => Json(json!({ "ok": true, "project": project })).into_response(),
        Err(e) => client_err(e),
    }
}

async fn visual_project_get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match imaginarium_core::visual_get_project(&state.cfg, &id) {
        Ok(project) => Json(json!({ "ok": true, "project": project })).into_response(),
        Err(e) => err_response(StatusCode::NOT_FOUND, e),
    }
}

#[derive(Deserialize)]
struct VisualCommandsBody {
    #[serde(default)]
    actor: Option<String>,
    #[serde(default)]
    command: Option<imaginarium_core::visual_core::VisualCommand>,
    #[serde(default)]
    commands: Vec<imaginarium_core::visual_core::VisualCommand>,
}

async fn visual_project_commands(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut body): Json<VisualCommandsBody>,
) -> Response {
    let actor = match body.actor.as_deref() {
        Some("human") => imaginarium_core::audio_core::Actor::Human,
        _ => imaginarium_core::audio_core::Actor::Agent,
    };
    if let Some(one) = body.command.take() {
        body.commands.insert(0, one);
    }
    if body.commands.is_empty() {
        return err_response(StatusCode::BAD_REQUEST, "command or commands required");
    }
    if let Err(msg) = validate_remote_visual_commands(&state, &body.commands) {
        return err_response(StatusCode::BAD_REQUEST, msg);
    }
    match imaginarium_core::visual_apply_commands(&state.cfg, &id, actor, &body.commands) {
        Ok(res) => {
            let actor_str = match actor {
                imaginarium_core::audio_core::Actor::Human => "human",
                imaginarium_core::audio_core::Actor::Agent => "agent",
            };
            crate::visual_ws::broadcast_visual_project_delta(
                &state,
                &id,
                actor_str,
                &res.project,
                json!(res.outcomes),
            );
            Json(json!({ "ok": true, "result": res })).into_response()
        }
        Err(e) => client_err(e),
    }
}

#[derive(Deserialize)]
struct VisualEvalWgslBody {
    #[serde(default = "default_visual_layer_id")]
    layer_id: String,
    code: String,
    #[serde(default = "default_visual_entry_point")]
    entry_point: String,
    #[serde(default = "default_visual_feedback_taps")]
    feedback_taps: u8,
    #[serde(default)]
    actor: Option<String>,
}

fn default_visual_layer_id() -> String {
    "bg".to_string()
}

fn default_visual_entry_point() -> String {
    "fs_main".to_string()
}

fn default_visual_feedback_taps() -> u8 {
    1
}

async fn visual_project_eval_wgsl(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<VisualEvalWgslBody>,
) -> Response {
    let actor = match body.actor.as_deref() {
        Some("human") => imaginarium_core::audio_core::Actor::Human,
        _ => imaginarium_core::audio_core::Actor::Agent,
    };
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_eval_wgsl_on_layer(
            &cfg,
            &id,
            &body.layer_id,
            &body.code,
            &body.entry_point,
            body.feedback_taps,
            actor,
        )
    })
    .await;
    match res {
        Ok(Ok(eval)) => {
            if eval.compiled {
                if let Ok(proj) = imaginarium_core::visual_get_project(&state.cfg, &eval.project_id)
                {
                    let actor_str = match actor {
                        imaginarium_core::audio_core::Actor::Human => "human",
                        imaginarium_core::audio_core::Actor::Agent => "agent",
                    };
                    crate::visual_ws::broadcast_visual_project_delta(
                        &state,
                        &eval.project_id,
                        actor_str,
                        &proj,
                        json!([{ "applied": eval.applied, "summary": eval.summary }]),
                    );
                }
            }
            Json(json!({ "ok": eval.compiled, "eval": eval })).into_response()
        }
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct VisualCheckpointCreateBody {
    #[serde(default = "default_vchk_label")]
    label: String,
}

fn default_vchk_label() -> String {
    "checkpoint".to_string()
}

async fn visual_checkpoints_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match imaginarium_core::visual_checkpoint_list(&state.cfg, &id) {
        Ok(checkpoints) => Json(json!({ "ok": true, "checkpoints": checkpoints })).into_response(),
        Err(e) => client_err(e),
    }
}

async fn visual_checkpoints_create(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<VisualCheckpointCreateBody>,
) -> Response {
    match imaginarium_core::visual_checkpoint_create(&state.cfg, &id, &body.label) {
        Ok(checkpoint) => Json(json!({ "ok": true, "checkpoint": checkpoint })).into_response(),
        Err(e) => client_err(e),
    }
}

async fn visual_checkpoints_rollback(
    State(state): State<AppState>,
    Path((id, chk_id)): Path<(String, String)>,
) -> Response {
    match imaginarium_core::visual_checkpoint_rollback(&state.cfg, &id, &chk_id) {
        Ok(project) => {
            crate::visual_ws::broadcast_visual_project_delta(
                &state,
                &id,
                "human",
                &project,
                json!([{ "applied": true, "summary": "rolled back checkpoint" }]),
            );
            Json(json!({ "ok": true, "project": project })).into_response()
        }
        Err(e) => client_err(e),
    }
}

async fn visual_project_capture(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<imaginarium_core::VisualCaptureRequest>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_capture_frame_to_library(&cfg, &id, &req, &library, &jobs)
    })
    .await;
    match res {
        Ok(Ok(cap)) => Json(json!({ "ok": true, "capture": cap })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn visual_project_render(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<imaginarium_core::VisualRenderRequest>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_render_clip_to_library(&cfg, &id, &req, &library, &jobs)
    })
    .await;
    match res {
        Ok(Ok(render)) => Json(json!({ "ok": true, "render": render })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn visual_project_evolve(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<imaginarium_core::visual_engine::VisualEvolveRequest>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let pid = id.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_evolve_look_to_library(&cfg, &pid, &req, &library, &jobs)
    })
    .await;
    match res {
        Ok(Ok(evo)) => {
            if evo.mounted_winner {
                if let Ok(proj) = imaginarium_core::visual_get_project(&state.cfg, &id) {
                    crate::visual_ws::broadcast_visual_project_delta(
                        &state,
                        &id,
                        "agent",
                        &proj,
                        json!([{ "applied": true, "summary": format!("evolved winner mounted (fitness={:.3})", evo.candidates.first().map(|c| c.fitness).unwrap_or(0.0)) }]),
                    );
                }
            }
            Json(json!({ "ok": true, "evolve": evo })).into_response()
        }
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct VisualEventsQuery {
    #[serde(default = "default_true_q")]
    unread_only: bool,
    #[serde(default = "default_true_q")]
    mark_read: bool,
}

fn default_true_q() -> bool {
    true
}

async fn visual_project_events(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<VisualEventsQuery>,
) -> Response {
    match imaginarium_core::visual_read_events(&state.cfg, &id, q.unread_only, q.mark_read) {
        Ok(events) => Json(json!({ "ok": true, "events": events })).into_response(),
        Err(e) => client_err(e),
    }
}

async fn visual_io_status() -> Response {
    Json(json!({
        "ok": true,
        "capabilities": imaginarium_core::visual_io::io_capabilities(),
    }))
    .into_response()
}

async fn visual_io_midi() -> Response {
    Json(json!({
        "ok": true,
        "midi": imaginarium_core::visual_io::list_midi_devices(),
    }))
    .into_response()
}

async fn visual_io_osc_send(
    Json(req): Json<imaginarium_core::visual_io::OscSendRequest>,
) -> Response {
    let res =
        tokio::task::spawn_blocking(move || imaginarium_core::visual_io::send_osc_message(&req))
            .await;
    match res {
        Ok(Ok(osc)) => Json(json!({ "ok": true, "osc": osc })).into_response(),
        Ok(Err(e)) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn visual_io_dmx_send(
    Json(req): Json<imaginarium_core::visual_io::LightingSendRequest>,
) -> Response {
    let res =
        tokio::task::spawn_blocking(move || imaginarium_core::visual_io::send_lighting_frame(&req))
            .await;
    match res {
        Ok(Ok(lighting)) => Json(json!({ "ok": true, "lighting": lighting })).into_response(),
        Ok(Err(e)) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
struct VisualSyncLightsBody {
    target: String,
    #[serde(default)]
    protocol: imaginarium_core::visual_io::LightingProtocol,
    #[serde(default)]
    color_hex: Option<String>,
    #[serde(default = "default_sync_brightness")]
    brightness: f32,
}

fn default_sync_brightness() -> f32 {
    1.0
}

async fn visual_project_sync_lights(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<VisualSyncLightsBody>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_sync_project_lights(
            &cfg,
            &id,
            body.protocol,
            &body.target,
            body.color_hex.as_deref(),
            body.brightness,
        )
    })
    .await;
    match res {
        Ok(Ok(sync)) => Json(json!({ "ok": true, "sync": sync })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn visual_project_shader_bundle_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let cfg = state.cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_project_shader_bundle(&cfg, &id)
    })
    .await;
    match res {
        Ok(Ok(bundle)) => Json(json!({ "ok": true, "shader_bundle": bundle })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn visual_project_audio_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Response {
    let cfg = state.cfg.clone();
    let library = state.library.clone();
    let res = tokio::task::spawn_blocking(move || {
        imaginarium_core::visual_project_audio_path(&cfg, &id, &library)
    })
    .await;
    let path = match res {
        Ok(Ok(Some(p))) => p,
        Ok(Ok(None)) => {
            return err_response(
                StatusCode::NOT_FOUND,
                "visual project has no linked audio source or audio project",
            );
        }
        Ok(Err(e)) => return client_err(e),
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let Ok(canon_audio) = std::fs::canonicalize(&path) else {
        return err_response(StatusCode::NOT_FOUND, "linked audio file missing on disk");
    };
    let lib_dir = state.cfg.library_dir();
    let forge_dir = state.cfg.data_home.join("audio-forge");
    let visual_dir = state.cfg.data_home.join("visual-forge");
    let in_allowed = [&lib_dir, &forge_dir, &visual_dir, &std::env::temp_dir()]
        .iter()
        .any(|root| {
            std::fs::canonicalize(root)
                .map(|cr| canon_audio.starts_with(&cr))
                .unwrap_or(false)
        });
    if !in_allowed {
        return err_response(
            StatusCode::FORBIDDEN,
            "linked audio path escaped library/forge confinement",
        );
    }
    let path = canon_audio;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "opus" => "audio/opus",
        "wav" => "audio/wav",
        _ => {
            return err_response(
                StatusCode::FORBIDDEN,
                "linked visual audio source is not an audio file",
            );
        }
    };
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok());
    stream_file_range(&path, mime, range).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn stream_file_sets_length_and_does_not_drop_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("00.bin");
        let data = vec![0xABu8; 128 * 1024];
        std::fs::write(&path, &data).unwrap();

        let res = stream_file(&path, "application/octet-stream").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers().get(CONTENT_LENGTH).unwrap(), "131072");
        assert_eq!(
            res.headers().get(CONTENT_TYPE).unwrap(),
            "application/octet-stream"
        );
        let got = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&got[..], &data[..]);
    }

    #[tokio::test]
    async fn stream_file_range_serves_partial_content_for_media_scrubbing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("track.wav");
        let data: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
        std::fs::write(&path, &data).unwrap();

        let res = stream_file_range(&path, "audio/wav", Some("bytes=100-199")).await;
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(res.headers().get(CONTENT_LENGTH).unwrap(), "100");
        assert_eq!(
            res.headers().get(CONTENT_RANGE).unwrap(),
            "bytes 100-199/4096"
        );
        let got = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&got[..], &data[100..200]);
    }

    #[tokio::test]
    async fn inline_svg_streams_carry_sandbox_csp_and_nosniff() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("00.svg");
        std::fs::write(&path, b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();

        let res = stream_file(&path, "image/svg+xml").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers()
                .get("x-content-type-options")
                .unwrap()
                .to_str()
                .unwrap(),
            "nosniff"
        );
        let csp = res
            .headers()
            .get("content-security-policy")
            .unwrap()
            .to_str()
            .unwrap();
        assert!(csp.contains("sandbox"), "missing sandbox in CSP: {csp}");
    }

    #[tokio::test]
    async fn s1_security_gates_block_bare_paths_read_paid_escalation_and_write_plugin_load() {
        use axum::http::Request;
        use tower::ServiceExt;

        let dir = tempfile::tempdir().unwrap();
        let mut cfg = imaginarium_core::Config {
            data_home: dir.path().to_path_buf(),
            config_path: dir.path().join("config.toml"),
            ..imaginarium_core::Config::default()
        };
        cfg.upstream.api_key_env = "__NO_XAI__".into();
        cfg.google.api_key_env = "__NO_GEMINI__".into();
        cfg.fal.api_key_env = "__NO_FAL__".into();
        imaginarium_core::paths::ensure_layout(&cfg.data_home).unwrap();

        let opts = crate::ServeOptions {
            bind: "127.0.0.1:8791".into(),
            allow_localhost_no_auth: false,
            allow_lan_review_no_auth: false,
        };
        let state = crate::build_app_state(cfg, &opts, Some("admin-node-tok".into())).unwrap();
        let (read_tok, write_tok) = {
            let store = state.tokens.lock().await;
            let r = store
                .mint("tv-read", imaginarium_core::tokens::TokenScope::Read)
                .unwrap()
                .token;
            let w = store
                .mint("agent-write", imaginarium_core::tokens::TokenScope::Write)
                .unwrap()
                .token;
            (r, w)
        };
        let app = api_router(state);

        // 1. Read token trying paid semantic audio_analyze -> 403 FORBIDDEN (H-01 fix!)
        let req_sem = Request::builder()
            .method("POST")
            .uri("/v1/audio/analyze")
            .header("authorization", format!("Bearer {read_tok}"))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"source":"01ABC","semantic":true}"#))
            .unwrap();
        let res_sem = app.clone().oneshot(req_sem).await.unwrap();
        assert_eq!(res_sem.status(), StatusCode::FORBIDDEN);

        // 2. Write token trying bare host path in POST /v1/reviews -> 400 BAD_REQUEST (C-01 G1 fix!)
        let req_rev = Request::builder()
            .method("POST")
            .uri("/v1/reviews")
            .header("authorization", format!("Bearer {write_tok}"))
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"title":"Leak","items":[{"id":"a","label":"a","source":"/etc/passwd"}]}"#,
            ))
            .unwrap();
        let res_rev = app.clone().oneshot(req_rev).await.unwrap();
        assert_eq!(res_rev.status(), StatusCode::BAD_REQUEST);

        // 3. Write token trying bare host path in POST /v1/visual-forge/projects -> 400 BAD_REQUEST
        let req_vf = Request::builder()
            .method("POST")
            .uri("/v1/visual-forge/projects")
            .header("authorization", format!("Bearer {write_tok}"))
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"Leak","audio_source":"/etc/passwd"}"#,
            ))
            .unwrap();
        let res_vf = app.clone().oneshot(req_vf).await.unwrap();
        assert_eq!(res_vf.status(), StatusCode::BAD_REQUEST);

        // 4. Write token trying external plugin load -> 403 FORBIDDEN (requires Admin, C-02 fix!)
        let req_plug = Request::builder()
            .method("POST")
            .uri("/v1/audio-forge/plugins/load")
            .header("authorization", format!("Bearer {write_tok}"))
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"project_id":"p1","track_id":"t1","plugin_path":"/tmp/evil.so","plugin_id":"x"}"#,
            ))
            .unwrap();
        let res_plug = app.clone().oneshot(req_plug).await.unwrap();
        assert_eq!(res_plug.status(), StatusCode::FORBIDDEN);

        // 5. DNS rebinding Host header -> 403 FORBIDDEN (C-03 fix!)
        let req_rebind = Request::builder()
            .method("GET")
            .uri("/v1/models")
            .header("host", "evil.attacker.com:8791")
            .header("authorization", format!("Bearer {read_tok}"))
            .body(Body::empty())
            .unwrap();
        let res_rebind = app.oneshot(req_rebind).await.unwrap();
        assert_eq!(res_rebind.status(), StatusCode::FORBIDDEN);
    }
}
