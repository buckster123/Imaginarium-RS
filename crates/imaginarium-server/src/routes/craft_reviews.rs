use super::{media_jobs::*, *};

#[derive(Debug, Deserialize)]
pub(super) struct CraftQuery {
    /// `?no_wait=true` returns a pending craft job immediately; poll it with
    /// `GET /v1/jobs/{id}` (or `/wait`) like any other job. Default = block
    /// until the render lands (the historic behavior).
    no_wait: Option<bool>,
}

pub(super) async fn craft_video_render(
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

pub(super) async fn craft_blender_presets(State(state): State<AppState>) -> impl IntoResponse {
    Json(imaginarium_core::blender::probe_status(&state.cfg))
}

pub(super) async fn craft_blender_render(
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

pub(super) async fn craft_svg_presets(State(state): State<AppState>) -> impl IntoResponse {
    Json(imaginarium_core::detect_svg_renderer(&state.cfg))
}

pub(super) async fn craft_svg_render(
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
pub(super) struct TokenCreateBody {
    label: String,
    scope: Option<String>,
}

pub(super) async fn tokens_list(State(state): State<AppState>) -> Response {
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

pub(super) async fn tokens_create(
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

pub(super) async fn tokens_revoke(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let store = state.tokens.lock().await;
    match store.revoke(&id) {
        Ok(true) => Json(json!({ "ok": true, "revoked": id })).into_response(),
        Ok(false) => err_response(StatusCode::NOT_FOUND, "token not found"),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ── Screening Room (/v1/reviews*) ──────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(super) struct ReviewsListQuery {
    limit: Option<usize>,
}

pub(super) async fn reviews_list(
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

pub(super) async fn reviews_create(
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

pub(super) async fn reviews_get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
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

pub(super) async fn reviews_delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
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
pub(super) struct ReviewDecideBody {
    verdict: String,
    #[serde(default)]
    selected_ids: Vec<String>,
    #[serde(default)]
    saved_shader_ids: Vec<String>,
    #[serde(default)]
    timeline_notes: Vec<imaginarium_core::reviews::TimelineNote>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    merge: bool,
}

pub(super) async fn reviews_decide(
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
    match store.decide_with_options(
        &id,
        verdict,
        body.selected_ids,
        body.saved_shader_ids,
        body.timeline_notes,
        body.note,
        body.merge,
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

pub(super) async fn reviews_item_content(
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
pub(super) async fn stream_file_range(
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

pub(super) fn parse_byte_range(header: &str, total: u64) -> Option<(u64, u64)> {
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

pub(super) async fn reviews_events(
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
