use super::*;

#[derive(Debug, Deserialize, Default)]
pub(super) struct ModelsQuery {
    license_tier: Option<String>,
}

pub(super) async fn models(
    State(state): State<AppState>,
    Query(q): Query<ModelsQuery>,
) -> Response {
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
pub(super) struct EstimateBody {
    kind: String,
    model: Option<String>,
    n: Option<u32>,
    duration: Option<u32>,
    chars: Option<usize>,
    /// Video only: 480p | 720p | 1080p. Omitted → 720p (studio/config default).
    resolution: Option<String>,
}

pub(super) async fn estimate_handler(Json(body): Json<EstimateBody>) -> Response {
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
pub(super) struct ImageGenBody {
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

pub(super) async fn image_gen(
    State(state): State<AppState>,
    Json(body): Json<ImageGenBody>,
) -> Response {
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
pub(super) struct ImageEditBody {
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

pub(super) async fn image_edit(
    State(state): State<AppState>,
    Json(body): Json<ImageEditBody>,
) -> Response {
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
pub(super) struct ImageDecomposeBody {
    image: String,
    prompt: Option<String>,
    model: Option<String>,
    resolution: Option<String>,
    thinking_level: Option<String>,
}

pub(super) async fn image_decompose(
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
pub(super) struct ImageUpscaleBody {
    image: String,
    model: Option<String>,
    resolution: Option<String>,
    gcs_uri: Option<String>,
}

pub(super) async fn image_upscale(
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
pub(super) struct VideoKeyframeBody {
    image: String,
    timestamp_s: f64,
}

#[derive(Debug, Deserialize)]
pub(super) struct VideoGenBody {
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
    /// Optional beat-pinned `timeline_guides` (max 8 entries, `vLLM-Omni` MiniMax H3).
    #[serde(default)]
    timeline_guides: Vec<imaginarium_core::TimelineGuide>,
    /// Optional request-time dynamic LoRAs (`[{name, filename, scale}]`, `vLLM-Omni`).
    #[serde(default)]
    loras: Vec<imaginarium_core::VideoLoraSpec>,
    /// Optional `-F "guide_files=@..."` media references for `timeline_guides`.
    #[serde(default)]
    guide_files: Vec<String>,
    /// Optional `vLLM-Omni` latent-tail continuation job reference (`library:{job_id}` or upstream `video_id`).
    #[serde(default)]
    continue_from: Option<String>,
    /// Optional `vLLM-Omni` continuation overlap frames (`5 + 17k`, default `22`).
    #[serde(default)]
    continue_overlap_frames: Option<u32>,
    /// Optional `vLLM-Omni` H3 audio conditioning mode (`auto` | `lock_source`).
    #[serde(default)]
    audio_mode: Option<String>,
    /// Optional curated `H3SigmaPreset` (`t2v_balanced_7`, `i2v_surreal_7`, etc.).
    #[serde(default)]
    sigma_preset: Option<String>,
    /// Optional `vLLM-Omni` `flow_shift` override.
    #[serde(default)]
    flow_shift: Option<f32>,
    /// Optional `vLLM-Omni` `audio_flow_shift` override.
    #[serde(default)]
    audio_flow_shift: Option<f32>,
    /// Optional `vLLM-Omni` `num_inference_steps` override.
    #[serde(default)]
    num_inference_steps: Option<u32>,
    /// Optional `vLLM-Omni` sampler (`euler` | `res_multistep` | `heun`).
    #[serde(default)]
    sampler: Option<String>,
    /// When true, return after submit without polling.
    no_wait: Option<bool>,
}

pub(super) async fn video_gen(
    State(state): State<AppState>,
    Json(body): Json<VideoGenBody>,
) -> Response {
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
    let guide_files = match body
        .guide_files
        .iter()
        .map(|s| media_from_node_input(s, &lib_root))
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(g) => g,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
    };
    let audio_mode = match body
        .audio_mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(imaginarium_core::H3AudioMode::parse)
        .transpose()
    {
        Ok(m) => m,
        Err(e) => return client_err(e),
    };
    let sigma_preset = match body
        .sigma_preset
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(imaginarium_core::H3SigmaPreset::parse)
        .transpose()
    {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let sampler = match body
        .sampler
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(imaginarium_core::H3SamplerKind::parse)
        .transpose()
    {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    for lora in &body.loras {
        if let Err(e) = imaginarium_core::validate_safe_lora_filename(&lora.filename) {
            return client_err(e);
        }
    }
    let h3_omni = if !body.loras.is_empty()
        || !guide_files.is_empty()
        || body.continue_from.is_some()
        || body.continue_overlap_frames.is_some()
        || audio_mode.is_some()
        || sigma_preset.is_some()
        || body.flow_shift.is_some()
        || body.audio_flow_shift.is_some()
        || body.num_inference_steps.is_some()
        || sampler.is_some()
    {
        Some(imaginarium_core::H3OmniOptions {
            loras: body.loras,
            guide_files,
            continue_from: body.continue_from,
            continue_overlap_frames: body.continue_overlap_frames,
            audio_mode,
            flow_shift: body.flow_shift,
            audio_flow_shift: body.audio_flow_shift,
            sigma_preset,
            num_inference_steps: body.num_inference_steps,
            sampler,
            seam_edit: None,
        })
    } else {
        None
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
                h3_omni,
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
pub(super) struct VideoEditBody {
    prompt: String,
    video: String,
    model: Option<String>,
    control_type: Option<String>,
    control_reference: Option<String>,
    mask_reference: Option<String>,
    control_context_scale: Option<f32>,
    no_wait: Option<bool>,
}

pub(super) async fn video_edit(
    State(state): State<AppState>,
    Json(body): Json<VideoEditBody>,
) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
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
pub(super) struct VideoExtendBody {
    prompt: String,
    video: String,
    duration: Option<u32>,
    model: Option<String>,
    no_wait: Option<bool>,
}

pub(super) async fn video_extend(
    State(state): State<AppState>,
    Json(body): Json<VideoExtendBody>,
) -> Response {
    let model = match parse_model_selector(body.model.as_deref()) {
        Ok(m) => m,
        Err(e) => return err_response(StatusCode::BAD_REQUEST, e),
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
pub(super) struct AudioAnalyzeBody {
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

pub(super) fn resolve_remote_library_ref(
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

pub(super) async fn audio_analyze(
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
pub(super) struct AudioSliceBody {
    source: String,
    start_s: f64,
    duration_s: f64,
    format: Option<String>,
    note: Option<String>,
}

pub(super) async fn audio_slice(
    State(state): State<AppState>,
    Json(body): Json<AudioSliceBody>,
) -> Response {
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
pub(super) struct SpeechGenBody {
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

pub(super) async fn audio_speech(
    State(state): State<AppState>,
    Json(body): Json<SpeechGenBody>,
) -> Response {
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
pub(super) struct MusicGenBody {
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

pub(super) async fn audio_music(
    State(state): State<AppState>,
    Json(body): Json<MusicGenBody>,
) -> Response {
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
pub(super) struct SfxGenBody {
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

pub(super) async fn audio_sfx(
    State(state): State<AppState>,
    Json(body): Json<SfxGenBody>,
) -> Response {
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
pub(super) struct ExtractFrameBody {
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

pub(super) async fn video_extract_frame(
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

pub(super) async fn video_qa_handler(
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
pub(super) struct ListQuery {
    limit: Option<usize>,
}

pub(super) async fn jobs_list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Response {
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match jobs.list_recent(q.limit.unwrap_or(imaginarium_core::jobs::JOB_LIST_DEFAULT)) {
        Ok(items) => Json(items).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub(super) async fn jobs_get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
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

pub(super) async fn jobs_wait(State(state): State<AppState>, Path(id): Path<String>) -> Response {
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
pub(super) struct ContentQuery {
    /// Asset index within the job (n>1 image batches) — default 0, the
    /// historic first-file behavior.
    i: Option<u32>,
}

pub(super) async fn library_content(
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

pub(super) fn attach_safe_media_headers(headers: &mut HeaderMap, content_type: &str) {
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
pub(super) async fn stream_file(path: &std::path::Path, content_type: &'static str) -> Response {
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
pub(super) async fn library_thumb(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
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
pub(super) struct LibraryImportBody {
    /// data URL or raw base64
    data: String,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    source_job_id: Option<String>,
}

pub(super) async fn library_import(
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
