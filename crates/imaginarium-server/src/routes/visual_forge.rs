use super::{craft_reviews::*, *};

// ── Visual Forge Mk2 (/v1/visual-forge/*) ───────────────────────────────────

pub(super) async fn visual_presets_list() -> Response {
    let presets = imaginarium_core::visual_list_presets();
    let anatomy = imaginarium_core::visual_list_anatomy_presets();
    let isf = imaginarium_core::visual_list_isf_shaders();
    Json(json!({ "ok": true, "presets": presets, "anatomy": anatomy, "isf": isf })).into_response()
}

pub(super) async fn visual_anatomy_list() -> Response {
    let anatomy = imaginarium_core::visual_list_anatomy_presets();
    Json(json!({ "ok": true, "anatomy": anatomy })).into_response()
}

pub(super) async fn visual_isf_list() -> Response {
    let isf = imaginarium_core::visual_list_isf_shaders();
    Json(json!({ "ok": true, "isf": isf })).into_response()
}

#[derive(Deserialize)]
pub(super) struct VisualIsfTranspileBody {
    source: String,
}

pub(super) async fn visual_isf_transpile(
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
pub(super) struct VisualLoadIsfBody {
    source: String,
    #[serde(default = "default_visual_layer_id")]
    layer_id: String,
    #[serde(default)]
    actor: Option<String>,
}

pub(super) async fn visual_project_load_isf(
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

pub(super) async fn visual_projects_list(State(state): State<AppState>) -> Response {
    match imaginarium_core::visual_list_projects(&state.cfg) {
        Ok(projects) => Json(json!({ "ok": true, "projects": projects })).into_response(),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub(super) async fn visual_projects_create(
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

pub(super) async fn visual_project_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match imaginarium_core::visual_get_project(&state.cfg, &id) {
        Ok(project) => Json(json!({ "ok": true, "project": project })).into_response(),
        Err(e) => err_response(StatusCode::NOT_FOUND, e),
    }
}

#[derive(Deserialize)]
pub(super) struct VisualCommandsBody {
    #[serde(default)]
    actor: Option<String>,
    #[serde(default)]
    command: Option<imaginarium_core::visual_core::VisualCommand>,
    #[serde(default)]
    commands: Vec<imaginarium_core::visual_core::VisualCommand>,
}

pub(super) async fn visual_project_commands(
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
pub(super) struct VisualEvalWgslBody {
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

pub(super) fn default_visual_layer_id() -> String {
    "bg".to_string()
}

pub(super) fn default_visual_entry_point() -> String {
    "fs_main".to_string()
}

pub(super) fn default_visual_feedback_taps() -> u8 {
    1
}

pub(super) async fn visual_project_eval_wgsl(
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
pub(super) struct VisualCheckpointCreateBody {
    #[serde(default = "default_vchk_label")]
    label: String,
}

pub(super) fn default_vchk_label() -> String {
    "checkpoint".to_string()
}

pub(super) async fn visual_checkpoints_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match imaginarium_core::visual_checkpoint_list(&state.cfg, &id) {
        Ok(checkpoints) => Json(json!({ "ok": true, "checkpoints": checkpoints })).into_response(),
        Err(e) => client_err(e),
    }
}

pub(super) async fn visual_checkpoints_create(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<VisualCheckpointCreateBody>,
) -> Response {
    match imaginarium_core::visual_checkpoint_create(&state.cfg, &id, &body.label) {
        Ok(checkpoint) => Json(json!({ "ok": true, "checkpoint": checkpoint })).into_response(),
        Err(e) => client_err(e),
    }
}

pub(super) async fn visual_checkpoints_rollback(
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

pub(super) async fn visual_project_capture(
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

pub(super) async fn visual_project_render(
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

pub(super) async fn visual_project_evolve(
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
pub(super) struct VisualEventsQuery {
    #[serde(default = "default_true_q")]
    unread_only: bool,
    #[serde(default = "default_true_q")]
    mark_read: bool,
}

pub(super) fn default_true_q() -> bool {
    true
}

pub(super) async fn visual_project_events(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<VisualEventsQuery>,
) -> Response {
    match imaginarium_core::visual_read_events(&state.cfg, &id, q.unread_only, q.mark_read) {
        Ok(events) => Json(json!({ "ok": true, "events": events })).into_response(),
        Err(e) => client_err(e),
    }
}

pub(super) async fn visual_io_status() -> Response {
    Json(json!({
        "ok": true,
        "capabilities": imaginarium_core::visual_io::io_capabilities(),
    }))
    .into_response()
}

pub(super) async fn visual_io_midi() -> Response {
    Json(json!({
        "ok": true,
        "midi": imaginarium_core::visual_io::list_midi_devices(),
    }))
    .into_response()
}

pub(super) async fn visual_io_osc_send(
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

pub(super) async fn visual_io_dmx_send(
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
pub(super) struct VisualSyncLightsBody {
    target: String,
    #[serde(default)]
    protocol: imaginarium_core::visual_io::LightingProtocol,
    #[serde(default)]
    color_hex: Option<String>,
    #[serde(default = "default_sync_brightness")]
    brightness: f32,
}

pub(super) fn default_sync_brightness() -> f32 {
    1.0
}

pub(super) async fn visual_project_sync_lights(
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

pub(super) async fn visual_project_shader_bundle_route(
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

pub(super) async fn visual_project_audio_stream(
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
