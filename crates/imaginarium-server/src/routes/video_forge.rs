//! HTTP routes for Pure-Rust `Video-Forge` (`/v1/video-forge/*`).
//!
//! Enforces `G1` remote media confinement (`canonical_remote_library_ref`) and `D6` confined
//! `{IMAGINARIUM_HOME}/loras/` leaf filename checks on every endpoint.

use super::*;
use imaginarium_core::reviews::{ReviewStore, TimelineNote};
use imaginarium_core::video_forge::{
    autoprompt_video_forge_project, build_h3_preset_sigmas, compose_h3_loras,
    compute_planned_slot_spans, export_selective_lora, extract_h3_audio_envelope_from_file,
    ingest_screening_verdict_for_project, inspect_h3_lora, list_confined_loras,
    plan_h3_continuation_chain, plan_selective_reroll, profile_png_mask_file,
    publish_project_to_screening_room, render_video_forge_project, resolve_confined_lora_path,
    run_h3_gemini_autoprompt_batch, H3AudioEnvelopeSpec, H3BlockSelection, H3ChainScheduleSpec,
    H3GeminiBatchRequest, H3LoraComposeInput, H3LoraComposeRequest, H3LoraExportRequest,
    H3LoraPreset, H3LoraRecipe, H3MaskProfileSpec, H3SigmaPreset, SafetensorsDtype,
    VideoForgeCreateRequest, VideoForgeStore,
};

pub(super) async fn vf_loras_list(State(state): State<AppState>) -> Response {
    let dir = state.cfg.loras_dir();
    match list_confined_loras(&dir) {
        Ok(loras) => Json(json!({
            "ok": true,
            "loras_dir_configured": true,
            "remote_lora_dir": state.cfg.minimax_omni.remote_lora_dir,
            "loras": loras,
        }))
        .into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Deserialize)]
pub(super) struct VfLoraInspectBody {
    filename: String,
}

pub(super) async fn vf_lora_inspect(
    State(state): State<AppState>,
    Json(body): Json<VfLoraInspectBody>,
) -> Response {
    let path = match resolve_confined_lora_path(&state.cfg.loras_dir(), &body.filename) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let res = tokio::task::spawn_blocking(move || inspect_h3_lora(&path)).await;
    match res {
        Ok(Ok(inspection)) => Json(json!({ "ok": true, "inspection": inspection })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
pub(super) struct VfLoraExportBody {
    source: String,
    output: String,
    #[serde(default = "default_one_f64")]
    strength: f64,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    selection: Option<H3BlockSelection>,
    #[serde(default)]
    recipe: Option<H3LoraRecipe>,
    #[serde(default)]
    base_schedule: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

fn default_one_f64() -> f64 {
    1.0
}

pub(super) async fn vf_lora_export(
    State(state): State<AppState>,
    Json(body): Json<VfLoraExportBody>,
) -> Response {
    let loras_dir = state.cfg.loras_dir();
    let source_path = match resolve_confined_lora_path(&loras_dir, &body.source) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let output_path = match resolve_confined_lora_path(&loras_dir, &body.output) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let preset = match body
        .preset
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(H3LoraPreset::parse)
        .transpose()
    {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let req = H3LoraExportRequest {
        source_path,
        output_path,
        strength: body.strength,
        preset,
        selection: body.selection,
        recipe: body.recipe,
        base_schedule: body.base_schedule,
        overwrite: body.overwrite,
    };
    let res = tokio::task::spawn_blocking(move || export_selective_lora(&req)).await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "export": report })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
pub(super) struct VfLoraComposeItemBody {
    source: String,
    #[serde(default = "default_one_f64")]
    strength: f64,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    selection: Option<H3BlockSelection>,
    #[serde(default)]
    recipe: Option<H3LoraRecipe>,
}

#[derive(Deserialize)]
pub(super) struct VfLoraComposeBody {
    inputs: Vec<VfLoraComposeItemBody>,
    output: String,
    #[serde(default)]
    output_dtype: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

pub(super) async fn vf_lora_compose(
    State(state): State<AppState>,
    Json(body): Json<VfLoraComposeBody>,
) -> Response {
    let loras_dir = state.cfg.loras_dir();
    let output_path = match resolve_confined_lora_path(&loras_dir, &body.output) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let output_dtype = match body
        .output_dtype
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(SafetensorsDtype::parse)
        .transpose()
    {
        Ok(d) => d,
        Err(e) => return client_err(e),
    };

    let mut inputs = Vec::with_capacity(body.inputs.len());
    for item in body.inputs {
        let source_path = match resolve_confined_lora_path(&loras_dir, &item.source) {
            Ok(p) => p,
            Err(e) => return client_err(e),
        };
        let preset = match item
            .preset
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(H3LoraPreset::parse)
            .transpose()
        {
            Ok(p) => p,
            Err(e) => return client_err(e),
        };
        inputs.push(H3LoraComposeInput {
            source_path,
            strength: item.strength,
            preset,
            selection: item.selection,
            recipe: item.recipe,
        });
    }

    let req = H3LoraComposeRequest {
        inputs,
        output_path,
        output_dtype,
        overwrite: body.overwrite,
    };
    let res = tokio::task::spawn_blocking(move || compose_h3_loras(&req)).await;
    match res {
        Ok(Ok(report)) => Json(json!({ "ok": true, "compose": report })).into_response(),
        Ok(Err(e)) => client_err(e),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
pub(super) struct VfTimelinePlanBody {
    #[serde(flatten)]
    schedule: H3ChainScheduleSpec,
    #[serde(default)]
    sigma_preset: Option<String>,
    #[serde(default)]
    steps: Option<usize>,
}

pub(super) async fn vf_timeline_plan(Json(body): Json<VfTimelinePlanBody>) -> Response {
    let plan = match plan_h3_continuation_chain(&body.schedule) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let sigma_schedule = match body
        .sigma_preset
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_p) => {
            let preset = match H3SigmaPreset::parse(raw_p) {
                Ok(p) => p,
                Err(e) => return client_err(e),
            };
            match build_h3_preset_sigmas(preset, body.steps.unwrap_or(20)) {
                Ok(s) => Some(s),
                Err(e) => return client_err(e),
            }
        }
        None => None,
    };
    Json(json!({
        "ok": true,
        "plan": plan,
        "sigma_schedule": sigma_schedule,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct VfAudioEnvelopeBody {
    audio_source: String,
    #[serde(default)]
    spec: H3AudioEnvelopeSpec,
    #[serde(default = "default_true_bool")]
    import_chart: bool,
}

fn default_true_bool() -> bool {
    true
}

pub(super) async fn vf_audio_envelope(
    State(state): State<AppState>,
    Json(body): Json<VfAudioEnvelopeBody>,
) -> Response {
    let lib_root = state.cfg.library_dir();
    let (audio_path, src_job_id) = match resolve_remote_library_ref(&body.audio_source, &lib_root) {
        Ok(pair) => pair,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let spec = body.spec.clone();
    let import_chart = body.import_chart;
    let res = tokio::task::spawn_blocking(move || {
        extract_h3_audio_envelope_from_file(&audio_path, &spec, import_chart)
    })
    .await;

    let (report, chart_bytes) = match res {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => return client_err(e),
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let mut chart_job_id: Option<String> = None;
    if let Some(png_bytes) = chart_bytes {
        if let Ok(jobs) = JobStore::open(&state.cfg.db_path()) {
            if let Ok(imported) = state.library.import_bytes(
                &jobs,
                &png_bytes,
                "h3_audio_envelope_chart.png",
                Some("H3 audio-reactive envelope diagnostic chart"),
                Some(&src_job_id),
                Some(&json!({ "source": "video_forge_audio_envelope", "mode": report.mode })),
            ) {
                chart_job_id = Some(imported.job_id.0);
            }
        }
    }

    Json(json!({
        "ok": true,
        "envelope": report,
        "chart_job_id": chart_job_id,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct VfMaskProfileBody {
    mask_source: String,
    #[serde(default)]
    spec: H3MaskProfileSpec,
    #[serde(default = "default_true_bool")]
    import_preview: bool,
}

pub(super) async fn vf_mask_profile(
    State(state): State<AppState>,
    Json(body): Json<VfMaskProfileBody>,
) -> Response {
    let lib_root = state.cfg.library_dir();
    let (mask_path, src_job_id) = match resolve_remote_library_ref(&body.mask_source, &lib_root) {
        Ok(pair) => pair,
        Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
    };
    let spec = body.spec.clone();
    let want_preview = body.import_preview;

    let work_dir = std::env::temp_dir().join(format!("imaginarium-vf-mask-{}", JobId::new()));
    if let Err(e) = std::fs::create_dir_all(&work_dir) {
        return err_response(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let out_a = work_dir.join("mask_a.png");
    let out_prev = work_dir.join("mask_preview.png");
    let out_a_c = out_a.clone();
    let out_prev_c = out_prev.clone();

    let res = tokio::task::spawn_blocking(move || {
        profile_png_mask_file(
            &mask_path,
            &spec,
            &out_a_c,
            if want_preview {
                Some(out_prev_c.as_path())
            } else {
                None
            },
        )
    })
    .await;

    let (w, h) = match res {
        Ok(Ok(dims)) => dims,
        Ok(Err(e)) => {
            let _ = std::fs::remove_dir_all(&work_dir);
            return client_err(e);
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work_dir);
            return err_response(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    };

    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work_dir);
            return err_response(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    };

    let mask_bytes = match std::fs::read(&out_a) {
        Ok(b) => b,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work_dir);
            return err_response(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    };
    let mask_job = match state.library.import_bytes(
        &jobs,
        &mask_bytes,
        "mask_a.png",
        Some("H3 spatial profiled mask A"),
        Some(&src_job_id),
        Some(&json!({ "source": "video_forge_mask_profile", "width": w, "height": h })),
    ) {
        Ok(j) => j,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work_dir);
            return client_err(e);
        }
    };

    let mut preview_job_id = None;
    if want_preview {
        if let Ok(prev_bytes) = std::fs::read(&out_prev) {
            if let Ok(pj) = state.library.import_bytes(
                &jobs,
                &prev_bytes,
                "mask_profile_preview.png",
                Some("H3 3-panel spatial mask profile preview"),
                Some(&src_job_id),
                None,
            ) {
                preview_job_id = Some(pj.job_id.0);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work_dir);

    Json(json!({
        "ok": true,
        "width": w,
        "height": h,
        "mask_job_id": mask_job.job_id.0,
        "preview_job_id": preview_job_id,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct VfAutopromptBody {
    anchors: Vec<String>,
    #[serde(default)]
    loop_all: bool,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    use_shared_guidance: bool,
    #[serde(default)]
    shared_guidance: Option<String>,
    #[serde(default)]
    pair_guidances: Vec<String>,
    #[serde(default)]
    loop_guidance: Option<String>,
    #[serde(default)]
    lora_trigger: Option<String>,
    #[serde(default)]
    shared_audio_prompt: Option<String>,
    #[serde(default)]
    wrap_h3_fl2va_duration_s: Option<f64>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    thinking_level: Option<String>,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    force_refresh: bool,
}

pub(super) async fn vf_autoprompt(
    State(state): State<AppState>,
    Json(body): Json<VfAutopromptBody>,
) -> Response {
    let lib_root = state.cfg.library_dir();
    let mut anchors = Vec::with_capacity(body.anchors.len());
    for raw in &body.anchors {
        match canonical_remote_library_ref(raw, &lib_root) {
            Ok(cref) => anchors.push(MediaRef::Path { path: cref }),
            Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
        }
    }
    let preset = match body
        .preset
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(imaginarium_core::H3SystemPromptPreset::parse)
        .transpose()
    {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let req = H3GeminiBatchRequest {
        anchors,
        loop_all: body.loop_all,
        preset,
        use_shared_guidance: body.use_shared_guidance,
        shared_guidance: body.shared_guidance,
        pair_guidances: body.pair_guidances,
        loop_guidance: body.loop_guidance,
        lora_trigger: body.lora_trigger,
        shared_audio_prompt: body.shared_audio_prompt,
        wrap_h3_fl2va_duration_s: body.wrap_h3_fl2va_duration_s,
        model: body.model,
        thinking_level: body.thinking_level,
        seed: body.seed,
        force_refresh: body.force_refresh,
    };
    match run_h3_gemini_autoprompt_batch(&state.cfg, &jobs, &state.library, &req).await {
        Ok(report) => Json(json!({ "ok": true, "autoprompt": report })).into_response(),
        Err(e) => client_err(e),
    }
}

pub(super) async fn vf_projects_list(State(state): State<AppState>) -> Response {
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.list_projects() {
        Ok(projects) => Json(json!({ "ok": true, "projects": projects })).into_response(),
        Err(e) => client_err(e),
    }
}

pub(super) async fn vf_projects_create(
    State(state): State<AppState>,
    Json(mut body): Json<VideoForgeCreateRequest>,
) -> Response {
    let lib_root = state.cfg.library_dir();
    // Enforce G1 confinement on every remote media ref & D6 confinement on every LoRA filename!
    for lora in &body.loras {
        if let Err(e) = imaginarium_core::validate_safe_lora_filename(&lora.filename) {
            return client_err(e);
        }
    }
    if let Some(ref master_aud) = body.master_audio_job_id {
        if let Err(msg) = canonical_remote_library_ref(master_aud, &lib_root) {
            return err_response(StatusCode::BAD_REQUEST, msg);
        }
    }
    for src in &mut body.sources {
        if let Some(ref raw) = src.anchor_media {
            match canonical_remote_library_ref(raw, &lib_root) {
                Ok(c) => src.anchor_media = Some(c),
                Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
            }
        }
        if let Some(ref raw) = src.last_frame_media {
            match canonical_remote_library_ref(raw, &lib_root) {
                Ok(c) => src.last_frame_media = Some(c),
                Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
            }
        }
        if let Some(ref raw) = src.existing_video_job_id {
            if let Err(msg) = canonical_remote_library_ref(raw, &lib_root) {
                return err_response(StatusCode::BAD_REQUEST, msg);
            }
        }
        for list in [
            &mut src.reference_images,
            &mut src.reference_videos,
            &mut src.reference_audios,
        ] {
            for item in list.iter_mut() {
                match canonical_remote_library_ref(item, &lib_root) {
                    Ok(c) => *item = c,
                    Err(msg) => return err_response(StatusCode::BAD_REQUEST, msg),
                }
            }
        }
    }

    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.create_project(body) {
        Ok(project) => {
            let spans = compute_planned_slot_spans(&project);
            Json(json!({ "ok": true, "project": project, "planned_spans": spans })).into_response()
        }
        Err(e) => client_err(e),
    }
}

pub(super) async fn vf_project_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.get_project(&id) {
        Ok(project) => {
            let spans = compute_planned_slot_spans(&project);
            Json(json!({ "ok": true, "project": project, "planned_spans": spans })).into_response()
        }
        Err(e) => client_err(e),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct VfProjectAutopromptBody {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    thinking_level: Option<String>,
    #[serde(default)]
    force_refresh: bool,
}

pub(super) async fn vf_project_autoprompt(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<VfProjectAutopromptBody>,
) -> Response {
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    let mut project = match store.get_project(&id) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match autoprompt_video_forge_project(
        &state.cfg,
        &jobs,
        &state.library,
        &mut project,
        body.model,
        body.thinking_level,
        body.force_refresh,
    )
    .await
    {
        Ok(report) => {
            if let Err(e) = store.save_project(&project) {
                return client_err(e);
            }
            Json(json!({ "ok": true, "project": project, "autoprompt": report })).into_response()
        }
        Err(e) => client_err(e),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct VfProjectRerollBody {
    #[serde(default)]
    slot_ids: Vec<String>,
    #[serde(default)]
    timeline_notes: Vec<TimelineNote>,
    #[serde(default)]
    review_id: Option<String>,
    #[serde(default)]
    ingest_active_review: bool,
}

pub(super) async fn vf_project_reroll(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<VfProjectRerollBody>,
) -> Response {
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    let mut project = match store.get_project(&id) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };

    let plan_res = if body.review_id.is_some() || body.ingest_active_review {
        let rev_store = match ReviewStore::open(&state.cfg.db_path()) {
            Ok(rs) => rs,
            Err(e) => return client_err(e),
        };
        ingest_screening_verdict_for_project(&mut project, &rev_store, body.review_id.as_deref())
    } else {
        let salt = format!("http:{}:{}", id, JobId::new());
        plan_selective_reroll(&mut project, &body.slot_ids, &body.timeline_notes, &salt)
    };

    match plan_res {
        Ok(plan) => {
            if let Err(e) = store.save_project(&project) {
                return client_err(e);
            }
            Json(json!({ "ok": true, "project": project, "reroll_plan": plan })).into_response()
        }
        Err(e) => client_err(e),
    }
}

#[derive(Deserialize)]
pub(super) struct VfProjectRenderBody {
    #[serde(default = "default_true_bool")]
    assemble_master: bool,
}

impl Default for VfProjectRenderBody {
    fn default() -> Self {
        Self {
            assemble_master: true,
        }
    }
}

pub(super) async fn vf_project_render(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<VfProjectRenderBody>>,
) -> Response {
    let assemble = body.map(|Json(b)| b.assemble_master).unwrap_or(true);
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    let jobs = match JobStore::open(&state.cfg.db_path()) {
        Ok(j) => j,
        Err(e) => return err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match render_video_forge_project(
        &state.cfg,
        &state.client,
        &jobs,
        &state.library,
        &store,
        &id,
        assemble,
    )
    .await
    {
        Ok(report) => {
            let project = store.get_project(&id).ok();
            Json(json!({ "ok": true, "render": report, "project": project })).into_response()
        }
        Err(e) => client_err(e),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct VfPublishReviewBody {
    #[serde(default)]
    question: Option<String>,
}

pub(super) async fn vf_project_publish_review(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<VfPublishReviewBody>>,
) -> Response {
    let question = body.and_then(|Json(b)| b.question);
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    let mut project = match store.get_project(&id) {
        Ok(p) => p,
        Err(e) => return client_err(e),
    };
    let rev_store = match ReviewStore::open(&state.cfg.db_path()) {
        Ok(rs) => rs,
        Err(e) => return client_err(e),
    };
    match publish_project_to_screening_room(&mut project, &rev_store, &state.library, question) {
        Ok(review) => {
            if let Err(e) = store.save_project(&project) {
                return client_err(e);
            }
            Json(json!({ "ok": true, "review": review, "project": project })).into_response()
        }
        Err(e) => client_err(e),
    }
}

pub(super) async fn vf_checkpoints_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.list_checkpoints(&id) {
        Ok(checkpoints) => Json(json!({ "ok": true, "checkpoints": checkpoints })).into_response(),
        Err(e) => client_err(e),
    }
}

#[derive(Deserialize, Default)]
pub(super) struct VfCheckpointCreateBody {
    #[serde(default)]
    label: String,
}

pub(super) async fn vf_checkpoints_create(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<VfCheckpointCreateBody>>,
) -> Response {
    let label = body.map(|Json(b)| b.label).unwrap_or_default();
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.create_checkpoint(&id, &label) {
        Ok(checkpoint) => Json(json!({ "ok": true, "checkpoint": checkpoint })).into_response(),
        Err(e) => client_err(e),
    }
}

pub(super) async fn vf_checkpoint_rollback(
    State(state): State<AppState>,
    Path((id, chk_id)): Path<(String, String)>,
) -> Response {
    let store = match VideoForgeStore::open(state.cfg.video_forge_dir()) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.rollback_checkpoint(&id, &chk_id) {
        Ok(project) => Json(json!({ "ok": true, "project": project })).into_response(),
        Err(e) => client_err(e),
    }
}
