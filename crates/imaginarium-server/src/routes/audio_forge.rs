use super::{craft_reviews::*, *};

// ── Audio Forge (/v1/audio-forge/*) ─────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(super) struct ForgeProjectCreateBody {
    name: String,
    #[serde(default = "default_forge_bpm")]
    bpm: f64,
    #[serde(default)]
    key_hint: Option<String>,
    #[serde(default)]
    seed: Option<u64>,
}

pub(super) fn default_forge_bpm() -> f64 {
    128.0
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeCommandsBody {
    #[serde(default)]
    actor: imaginarium_core::audio_core::Actor,
    commands: Vec<imaginarium_core::audio_core::AudioCommand>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeCheckpointCreateBody {
    label: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeRenderBody {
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
pub(super) struct ForgeAnalyzeBody {
    #[serde(default)]
    start_beat: f64,
    #[serde(default = "default_forge_end_beat")]
    end_beat: f64,
    #[serde(default)]
    spectrogram: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeAnalyzeSourceBody {
    source: String,
    #[serde(default)]
    spectrogram: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeAuditionBody {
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

pub(super) fn default_forge_end_beat() -> f64 {
    16.0
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeEventsQuery {
    #[serde(default)]
    unread_only: bool,
    #[serde(default)]
    mark_read: bool,
}

pub(super) async fn forge_projects_list(State(state): State<AppState>) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.list_projects() {
        Ok(projects) => Json(json!({ "ok": true, "projects": projects })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub(super) async fn forge_projects_create(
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

pub(super) async fn forge_project_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.load_project(&id) {
        Ok(project) => Json(json!({ "ok": true, "project": project })).into_response(),
        Err(e) => err_response(StatusCode::NOT_FOUND, e.to_string()),
    }
}

pub(super) async fn forge_project_commands(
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

pub(super) async fn forge_checkpoints_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(e) => return client_err(e),
    };
    match store.list_checkpoints(&id) {
        Ok(checkpoints) => Json(json!({ "ok": true, "checkpoints": checkpoints })).into_response(),
        Err(e) => err_response(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub(super) async fn forge_checkpoints_create(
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

pub(super) async fn forge_checkpoint_rollback(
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

pub(super) async fn forge_project_render(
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

pub(super) async fn forge_project_analyze(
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

pub(super) async fn forge_analyze_source(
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

pub(super) async fn forge_project_audition(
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

pub(super) async fn forge_project_events(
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
pub(super) struct ForgeSampleIngestBody {
    sample_id: String,
    source: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    auto_trim_mic: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeSampleUploadMicBody {
    sample_id: String,
    /// Base64 or `data:audio/...;base64,...` encoded WAV/WebM/OGG/M4A audio bytes.
    audio_b64: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default = "default_true_flag")]
    auto_trim_mic: bool,
}

pub(super) fn default_true_flag() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeSampleRecipeBody {
    ops: Vec<imaginarium_core::audio_sample_forge::SampleOp>,
    #[serde(default)]
    replace: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeSampleSliceBody {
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

pub(super) fn default_slice_sens() -> f32 {
    0.5
}
pub(super) fn default_slice_min_ms() -> f32 {
    60.0
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeSamplePitchToMidiBody {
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

pub(super) fn default_hum_pat() -> String {
    "hum_melody".to_string()
}
pub(super) fn default_hum_subdiv() -> u8 {
    4
}
pub(super) fn default_hum_min_ms() -> f32 {
    70.0
}
pub(super) fn default_hum_min_conf() -> f32 {
    0.25
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeSampleBounceBody {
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

pub(super) fn default_bounce_end() -> f64 {
    4.0
}

pub(super) async fn forge_sample_ingest(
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

pub(super) async fn forge_sample_upload_mic(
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

pub(super) async fn forge_sample_inspect(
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

pub(super) async fn forge_sample_audio(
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

pub(super) async fn forge_sample_recipe(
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

pub(super) async fn forge_sample_slice(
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

pub(super) async fn forge_sample_pitch_to_midi(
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

pub(super) async fn forge_sample_bounce(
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
pub(super) struct ForgeSynthMorphBody {
    track_id: String,
    preset_a: String,
    preset_b: String,
    #[serde(default = "default_morph_alpha")]
    alpha: f64,
}

pub(super) fn default_morph_alpha() -> f64 {
    0.5
}

#[derive(Debug, Deserialize)]
pub(super) struct ForgeSynthEvalDspBody {
    track_id: String,
    script: String,
    #[serde(default)]
    params: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    audition: bool,
}

pub(super) async fn forge_synths_list() -> Response {
    Json(json!({
        "ok": true,
        "models": imaginarium_core::audio_synths::list_synth_models(),
    }))
    .into_response()
}

pub(super) async fn forge_synth_manifest(Path(model_id): Path<String>) -> Response {
    match imaginarium_core::audio_synths::inspect_synth_manifest(&model_id) {
        Some(m) => Json(json!({ "ok": true, "manifest": m })).into_response(),
        None => err_response(
            StatusCode::NOT_FOUND,
            format!("unknown synth model '{model_id}'"),
        ),
    }
}

pub(super) async fn forge_synth_presets(Path(model_id): Path<String>) -> Response {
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

pub(super) async fn forge_synth_morph(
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

pub(super) async fn forge_synth_eval_dsp(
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
pub(super) struct ForgeClapScanQuery {
    #[serde(default)]
    dirs: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ForgeClapInspectBody {
    plugin_path: String,
    plugin_id: String,
}

pub(super) async fn forge_clap_scan(Query(q): Query<ForgeClapScanQuery>) -> Response {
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

pub(super) async fn forge_clap_inspect(Json(body): Json<ForgeClapInspectBody>) -> Response {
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
pub(super) struct ForgePluginsScanQuery {
    #[serde(default)]
    dirs: Option<String>,
    #[serde(default)]
    format: Option<String>,
}

pub(super) async fn forge_plugins_scan(Query(q): Query<ForgePluginsScanQuery>) -> Response {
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
pub(super) struct ForgePluginsInspectBody {
    plugin_path: String,
    plugin_id: String,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_plugin_inspect_limit")]
    limit: usize,
}

pub(super) fn default_plugin_inspect_limit() -> usize {
    40
}

pub(super) async fn forge_plugins_inspect(Json(body): Json<ForgePluginsInspectBody>) -> Response {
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
pub(super) struct ForgePluginsLoadBody {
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

pub(super) async fn forge_plugins_load(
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
pub(super) struct ForgePluginsSetBody {
    project_id: String,
    track_id: String,
    #[serde(default)]
    params: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    state_b64: Option<String>,
}

pub(super) async fn forge_plugins_set(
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
pub(super) struct ForgeEvolveBody {
    #[serde(flatten)]
    req: imaginarium_core::audio_synths::EvolveRequest,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    mount_track_id: Option<String>,
}

pub(super) async fn forge_evolve_instrument(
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
pub(super) struct ForgeChimeraBody {
    #[serde(flatten)]
    req: imaginarium_core::ForgeChimeraBreedRequest,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    mount_track_id: Option<String>,
}

pub(super) fn validate_remote_chimera_donor(
    raw: &str,
    lib_root: &std::path::Path,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("synth:") {
        return Ok(trimmed.to_string());
    }
    canonical_remote_library_ref(trimmed, lib_root)
}

pub(super) async fn forge_chimera_breed(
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

pub(super) async fn forge_compare_reference(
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
pub(super) struct CalibrationQuery {
    #[serde(default = "default_cal_limit")]
    limit: usize,
}
pub(super) fn default_cal_limit() -> usize {
    20
}

pub(super) async fn forge_calibration_history(
    State(state): State<AppState>,
    Query(q): Query<CalibrationQuery>,
) -> Response {
    match imaginarium_core::read_calibration_history(&state.cfg, q.limit) {
        Ok(h) => Json(json!({ "ok": true, "calibration": h })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
