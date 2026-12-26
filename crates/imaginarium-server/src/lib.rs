//! LAN HTTP API for Imaginarium-RS (Phase 3 + Phase 5 UI).

mod auth;
mod forge_ws;
mod routes;
mod static_files;
mod visual_ws;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use axum::Router;
use imaginarium_core::config::Config;
use imaginarium_core::library::Library;
use imaginarium_core::provider::ProviderRouter;
use imaginarium_core::rate_limit::RateLimiter;
use imaginarium_core::tokens::{is_loopback_bind, TokenStore};
use tokio::sync::Mutex;
use tower_http::trace::TraceLayer;
use tracing::info;

pub use forge_ws::ForgeWsBroadcast;
pub use routes::api_router;
pub use visual_ws::VisualWsBroadcast;

/// Default JSON body limit for lightweight control, metadata, and LAN review routes (2 MiB).
pub(crate) const DEFAULT_JSON_BODY_LIMIT: usize = 2 * 1024 * 1024;
/// Media upload / base64 import / timeline body limit (64 MiB).
pub(crate) const MAX_MEDIA_BODY_LIMIT: usize = 64 * 1024 * 1024;

/// Shared server state.
#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub client: Arc<ProviderRouter>,
    pub library: Arc<Library>,
    pub tokens: Arc<Mutex<TokenStore>>,
    /// Explicit opt-in to allow tokenless Admin access for genuinely-loopback peers.
    /// Set by the server constructor. The auth middleware additionally requires the
    /// real peer IP (via `ConnectInfo`) to be loopback — never just the bind string —
    /// so an embedder that mounts `api_router` without connect-info fails closed.
    pub allow_localhost_no_auth: bool,
    /// Explicit opt-in to allow tokenless Screening Room access (view & feedback ONLY)
    /// for genuinely private RFC1918 LAN peers (`192.168.x.x`, `10.x.x.x`, `172.16-31.x.x`, loopback).
    pub allow_lan_review_no_auth: bool,
    /// Broadcast channel notifying Screening Room SSE clients when reviews are added or decided.
    pub review_tx: tokio::sync::broadcast::Sender<String>,
    /// Broadcast channel pushing live Audio Forge deltas & telemetry over `/ws/audio/{id}`.
    pub forge_tx: tokio::sync::broadcast::Sender<ForgeWsBroadcast>,
    /// Broadcast channel pushing live Visual Forge deltas & dual-backend shader bundles over `/ws/visual/{id}`.
    pub visual_tx: tokio::sync::broadcast::Sender<VisualWsBroadcast>,
    /// Per-token bucket for paid upstream routes. `None` when `paid_rpm = 0`.
    pub rate_limiter: Option<RateLimiter>,
}

pub struct ServeOptions {
    pub bind: String,
    pub allow_localhost_no_auth: bool,
    pub allow_lan_review_no_auth: bool,
}

pub(crate) fn build_app_state(
    mut cfg: Config,
    opts: &ServeOptions,
    node_token: Option<String>,
) -> Result<AppState> {
    let loopback = is_loopback_bind(&opts.bind);
    let tokens = TokenStore::open(&cfg.tokens_db_path(), node_token)?;
    if !loopback && !tokens.has_any_auth()? && !opts.allow_lan_review_no_auth {
        bail!(
            "refusing non-loopback bind {} without auth — set IMAGINARIUM_TOKEN, \
             run `imaginarium token create`, or pass --allow-lan-review-no-auth for \
             screening-only LAN access",
            opts.bind
        );
    }
    if !loopback && !tokens.has_any_auth()? && opts.allow_lan_review_no_auth {
        tracing::warn!(
            bind = %opts.bind,
            "LAN Screening Room enabled without studio tokens: RFC1918 peers may view & decide \
             reviews; all generation/craft/admin routes remain locked (401)"
        );
    }
    if loopback && !tokens.has_any_auth()? && !opts.allow_localhost_no_auth {
        tracing::warn!(
            "no tokens configured on loopback bind; requests need a token unless \
             --allow-localhost-no-auth is set"
        );
    }

    cfg.server.bind = opts.bind.clone();
    cfg.server.allow_localhost_no_auth = opts.allow_localhost_no_auth;
    cfg.server.allow_lan_review_no_auth = opts.allow_lan_review_no_auth;

    let client = ProviderRouter::from_config(cfg.clone()).without_local_rate();
    if !client.has_any_provider_credentials() {
        tracing::warn!(
            "no upstream cloud provider keys configured (XAI_API_KEY / GEMINI_API_KEY / FAL_KEY) — \
             running in $0 local studio mode (Audio Forge, Visual Forge, Craft, Tier-0 Video QA, Screening Room)"
        );
    }
    let library = Library::new(cfg.library_dir());
    let rate_limiter = RateLimiter::from_limits(&cfg.limits);
    let (review_tx, _) = tokio::sync::broadcast::channel::<String>(64);
    let (forge_tx, _) = tokio::sync::broadcast::channel::<ForgeWsBroadcast>(128);
    let (visual_tx, _) = tokio::sync::broadcast::channel::<VisualWsBroadcast>(128);

    Ok(AppState {
        cfg: Arc::new(cfg),
        client: Arc::new(client),
        library: Arc::new(library),
        tokens: Arc::new(Mutex::new(tokens)),
        allow_localhost_no_auth: opts.allow_localhost_no_auth,
        allow_lan_review_no_auth: opts.allow_lan_review_no_auth,
        review_tx,
        forge_tx,
        visual_tx,
        rate_limiter,
    })
}

/// Build router + bind checks + listen.
pub async fn serve(cfg: Config, opts: ServeOptions) -> Result<()> {
    let node_token = cfg.resolve_node_token();
    let state = build_app_state(cfg, &opts, node_token)?;

    // Lightweight cross-process watcher so reviews created via CLI or MCP trigger
    // instant SSE updates in connected LAN Screening Room browsers.
    {
        let db_path = state.cfg.db_path();
        let tx = state.review_tx.clone();
        tokio::spawn(async move {
            let mut last_stamp = imaginarium_core::reviews::ReviewStore::open(&db_path)
                .ok()
                .and_then(|s| s.change_stamp().ok());
            let mut tick = tokio::time::interval(std::time::Duration::from_millis(600));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if tx.receiver_count() == 0 {
                    continue;
                }
                let next = imaginarium_core::reviews::ReviewStore::open(&db_path)
                    .ok()
                    .and_then(|s| s.change_stamp().ok());
                if next != last_stamp {
                    last_stamp = next;
                    let _ = tx.send("changed".into());
                }
            }
        });
    }

    // Lightweight cross-process watcher so Audio Forge mutations made via CLI or MCP
    // push live `state_delta` updates to connected `/ws/audio/{id}` browser viewports.
    {
        let watch_state = state.clone();
        tokio::spawn(async move {
            use std::collections::BTreeMap;
            let mut stamps: BTreeMap<String, String> = BTreeMap::new();
            let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if watch_state.forge_tx.receiver_count() == 0 {
                    continue;
                }
                let st = watch_state.clone();
                let changed: Vec<String> = tokio::task::spawn_blocking(move || {
                    let Ok(store) = imaginarium_core::open_forge_store(&st.cfg) else {
                        return Vec::new();
                    };
                    store
                        .list_projects()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|p| format!("{}|{}", p.id, p.updated_at.to_rfc3339()))
                        .collect()
                })
                .await
                .unwrap_or_default();

                for entry in changed {
                    if let Some((pid, ts)) = entry.split_once('|') {
                        let prev = stamps.get(pid).map(String::as_str);
                        if prev != Some(ts) {
                            let had_prev = prev.is_some();
                            stamps.insert(pid.to_string(), ts.to_string());
                            if had_prev {
                                let st = watch_state.clone();
                                let pid_owned = pid.to_string();
                                let _ = tokio::task::spawn_blocking(move || {
                                    if let Ok(store) = imaginarium_core::open_forge_store(&st.cfg) {
                                        if let Ok(proj) = store.load_project(&pid_owned) {
                                            forge_ws::broadcast_forge_project_delta(
                                                &st,
                                                &pid_owned,
                                                "external",
                                                &proj,
                                                serde_json::json!([]),
                                            );
                                        }
                                    }
                                })
                                .await;
                            }
                        }
                    }
                }
            }
        });
    }

    // Lightweight cross-process watcher so Visual Forge mutations made via CLI or MCP
    // push live `state_delta` + `shader_bundle` updates to connected `/ws/visual/{id}` stages.
    {
        let watch_state = state.clone();
        tokio::spawn(async move {
            use std::collections::BTreeMap;
            let mut stamps: BTreeMap<String, String> = BTreeMap::new();
            let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if watch_state.visual_tx.receiver_count() == 0 {
                    continue;
                }
                let st = watch_state.clone();
                let changed: Vec<String> = tokio::task::spawn_blocking(move || {
                    imaginarium_core::visual_list_projects(&st.cfg)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|p| format!("{}|{}", p.id, p.updated_at))
                        .collect()
                })
                .await
                .unwrap_or_default();

                for entry in changed {
                    if let Some((pid, ts)) = entry.split_once('|') {
                        let prev = stamps.get(pid).map(String::as_str);
                        if prev != Some(ts) {
                            let had_prev = prev.is_some();
                            stamps.insert(pid.to_string(), ts.to_string());
                            if had_prev {
                                let st = watch_state.clone();
                                let pid_owned = pid.to_string();
                                let _ = tokio::task::spawn_blocking(move || {
                                    if let Ok(proj) =
                                        imaginarium_core::visual_get_project(&st.cfg, &pid_owned)
                                    {
                                        visual_ws::broadcast_visual_project_delta(
                                            &st,
                                            &pid_owned,
                                            "external",
                                            &proj,
                                            serde_json::json!([]),
                                        );
                                    }
                                })
                                .await;
                            }
                        }
                    }
                }
            }
        });
    }

    // No wildcard CORS on an authenticated API. The embedded SPA is served from the
    // node's own origin (same-origin → no CORS needed); non-browser clients (CLI,
    // Slint app, ApexOS) ignore CORS entirely. A cross-origin browser deployment
    // should add an explicit `CorsLayer` origin allowlist here, never `allow_origin(Any)`.

    // The request span records method + path only — never the query string, which
    // can carry a `?token=` LAN token.
    let trace = TraceLayer::new_for_http().make_span_with(
        |req: &axum::http::Request<axum::body::Body>| {
            tracing::info_span!("request", method = %req.method(), path = %req.uri().path())
        },
    );

    let app = Router::new()
        .merge(routes::public_router())
        .merge(api_router(state.clone()))
        .merge(static_files::static_router())
        .layer(trace);

    let addr: SocketAddr = opts
        .bind
        .parse()
        .with_context(|| format!("invalid bind address: {}", opts.bind))?;
    info!(%addr, "imaginarium listening (API + UI)");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    // Connect-info exposes the real peer address to the auth middleware so the
    // localhost bypass can require a genuinely-loopback peer.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

pub async fn serve_from_config(
    cfg: Config,
    bind: Option<String>,
    allow_localhost_no_auth: bool,
    allow_lan_review_no_auth: bool,
) -> Result<()> {
    let bind = bind.unwrap_or_else(|| cfg.server.bind.clone());
    let allow_lan_review = allow_lan_review_no_auth || cfg.server.allow_lan_review_no_auth;
    serve(
        cfg,
        ServeOptions {
            bind,
            allow_localhost_no_auth,
            allow_lan_review_no_auth: allow_lan_review,
        },
    )
    .await
}

/// Resolve the `index`-th content file for a job (index 0 = the historic
/// first-media-file behavior). Delegates to the library's traversal-guarded
/// resolver so the content route, craft renders, and `library:` MediaRefs all
/// share one walk.
pub fn job_content_path(library_root: &Path, job_id: &str, index: u32) -> Option<PathBuf> {
    imaginarium_core::library::resolve_job_asset(library_root, job_id, index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    fn keyless_test_config(data_home: PathBuf) -> Config {
        let mut cfg = Config {
            data_home: data_home.clone(),
            config_path: data_home.join("config.toml"),
            ..Config::default()
        };
        cfg.upstream.api_key_env = "__IMAGINARIUM_TEST_NO_XAI_KEY__".into();
        cfg.google.api_key_env = "__IMAGINARIUM_TEST_NO_GEMINI_KEY__".into();
        cfg.fal.api_key_env = "__IMAGINARIUM_TEST_NO_FAL_KEY__".into();
        imaginarium_core::paths::ensure_layout(&cfg.data_home).unwrap();
        cfg
    }

    #[test]
    fn non_loopback_bind_without_auth_still_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = keyless_test_config(dir.path().to_path_buf());
        let opts = ServeOptions {
            bind: "0.0.0.0:8791".into(),
            allow_localhost_no_auth: false,
            allow_lan_review_no_auth: false,
        };
        let err = match build_app_state(cfg, &opts, None) {
            Ok(_) => panic!("non-loopback bind without auth must fail closed"),
            Err(e) => e.to_string(),
        };
        assert!(
            err.contains("refusing non-loopback bind"),
            "unexpected error: {err}"
        );
    }

    #[tokio::test]
    async fn keyless_local_forge_serve_boots_and_serves_audio_forge_while_cloud_gen_returns_503() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = keyless_test_config(dir.path().to_path_buf());
        let opts = ServeOptions {
            bind: "127.0.0.1:8791".into(),
            allow_localhost_no_auth: false,
            allow_lan_review_no_auth: false,
        };
        let token = "test-pi-forge-token-123456";
        let state = build_app_state(cfg, &opts, Some(token.to_string()))
            .expect("keyless local Forge server should construct cleanly");

        let app = Router::new()
            .merge(routes::public_router())
            .merge(api_router(state));

        // 1. Local Audio Forge project creation works with zero cloud API keys ($0 local DSP).
        let forge_req = Request::builder()
            .method("POST")
            .uri("/v1/audio-forge/projects")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Pi Forge Synth","bpm":128.0}"#))
            .unwrap();
        let forge_res = app.clone().oneshot(forge_req).await.unwrap();
        assert_eq!(forge_res.status(), StatusCode::OK);
        let forge_json: serde_json::Value =
            serde_json::from_slice(&to_bytes(forge_res.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(forge_json["ok"], true);
        assert_eq!(forge_json["project"]["name"], "Pi Forge Synth");

        // 2. Unconfigured cloud provider returns honest 503 SERVICE_UNAVAILABLE (not 502).
        let img_req = Request::builder()
            .method("POST")
            .uri("/v1/images/generations")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"prompt":"cybernetic nebula","model":"grok-imagine-image"}"#,
            ))
            .unwrap();
        let img_res = app.oneshot(img_req).await.unwrap();
        assert_eq!(img_res.status(), StatusCode::SERVICE_UNAVAILABLE);
        let img_json: serde_json::Value =
            serde_json::from_slice(&to_bytes(img_res.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(img_json["ok"], false);
        assert!(
            img_json["error"]
                .as_str()
                .unwrap_or("")
                .contains("missing credential"),
            "unexpected error payload: {img_json}"
        );
    }
}
