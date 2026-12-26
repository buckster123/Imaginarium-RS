//! Auth middleware — ApexOS agentd-compatible token gate with DNS-rebinding & CSWSH guards.

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{HOST, ORIGIN, RETRY_AFTER, UPGRADE};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use imaginarium_core::rate_limit::is_paid_upstream;
use imaginarium_core::tokens::{
    extract_presented_token, is_loopback_bind, AuthIdentity, TokenScope,
};
use imaginarium_core::{PRODUCT, VERSION};
use serde_json::json;

use crate::AppState;

pub(crate) fn rate_limit_response(retry_after_s: u64) -> Response {
    let mut res = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({
            "ok": false,
            "error_type": "rate_limit",
            "error": format!("paid-request rate limit — retry in {retry_after_s}s"),
            "retry_after_s": retry_after_s,
        })),
    )
        .into_response();
    if let Ok(val) = retry_after_s.to_string().parse() {
        res.headers_mut().insert(RETRY_AFTER, val);
    }
    res
}

#[derive(Clone)]
pub struct RequestAuth(pub AuthIdentity);

fn split_authority_host(authority: &str) -> &str {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((v6, _)) = rest.split_once(']') {
            return v6;
        }
    }
    trimmed
        .rsplit_once(':')
        .map(|(h, port)| {
            if port.chars().all(|c| c.is_ascii_digit()) && !h.contains(':') {
                h
            } else {
                trimmed
            }
        })
        .unwrap_or(trimmed)
}

fn is_allowed_host_header(host_header: &str, loopback_bind: bool) -> bool {
    let host_only = split_authority_host(host_header).to_ascii_lowercase();
    if host_only.is_empty() {
        return false;
    }
    if matches!(
        host_only.as_str(),
        "localhost" | "127.0.0.1" | "::1" | "0:0:0:0:0:0:0:1"
    ) {
        return true;
    }
    if loopback_bind {
        return false;
    }
    if let Ok(ip) = host_only.parse::<IpAddr>() {
        return imaginarium_core::reviews::is_private_lan_ip(ip);
    }
    // Single-label LAN hostname (e.g. `andre-laptop`) or `.local` / `.lan` / `.home.arpa` mDNS
    if !host_only.contains('.')
        || host_only.ends_with(".local")
        || host_only.ends_with(".lan")
        || host_only.ends_with(".home.arpa")
    {
        return host_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_');
    }
    false
}

fn origin_matches_host(origin: &str, host_header: Option<&str>) -> bool {
    let Ok(uri) = origin.trim().parse::<axum::http::Uri>() else {
        return false;
    };
    if !matches!(uri.scheme_str(), Some("http") | Some("https")) {
        return false;
    }
    let Some(auth) = uri.authority() else {
        return false;
    };
    let origin_host = auth.host().trim_matches(|c| c == '[' || c == ']');
    let origin_authority = match auth.port_u16() {
        Some(p) => format!("{origin_host}:{p}"),
        None => origin_host.to_string(),
    };
    // Allow local Vite dev server (:5179) talking to loopback daemon
    if matches!(
        origin_authority.to_ascii_lowercase().as_str(),
        "localhost:5179" | "127.0.0.1:5179"
    ) {
        return true;
    }
    if let Some(h) = host_header {
        let h_norm = h.trim().replace(['[', ']'], "");
        return origin_authority.eq_ignore_ascii_case(&h_norm);
    }
    matches!(
        origin_host.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1" | "[::1]"
    )
}

/// Validate `Host` (DNS-rebinding protection) and `Origin` / `Sec-Fetch-Site` (CSWSH & CSRF
/// protection on WebSocket upgrades and implicit loopback/LAN auth-bypass requests).
pub(crate) fn check_browser_origin_and_host(
    headers: &HeaderMap,
    loopback_bind: bool,
    enforce_same_origin: bool,
) -> Result<(), (StatusCode, &'static str)> {
    let host_hdr = headers.get(HOST).and_then(|v| v.to_str().ok());
    if let Some(h) = host_hdr {
        if !is_allowed_host_header(h, loopback_bind) {
            return Err((
                StatusCode::FORBIDDEN,
                "rejected invalid Host header (DNS rebinding guard)",
            ));
        }
    }
    if enforce_same_origin {
        if let Some(sfs) = headers
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
        {
            if sfs.eq_ignore_ascii_case("cross-site") {
                return Err((StatusCode::FORBIDDEN, "cross-site browser request rejected"));
            }
        }
        if let Some(origin) = headers.get(ORIGIN).and_then(|v| v.to_str().ok()) {
            if !origin_matches_host(origin, host_hdr) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "cross-origin browser request rejected",
                ));
            }
        }
    }
    Ok(())
}

pub async fn require_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let method = req.method().as_str();
    let required = required_scope(path, method);
    let loopback_bind = is_loopback_bind(&state.cfg.server.bind);
    let is_ws = path.starts_with("/ws/")
        || req
            .headers()
            .get(UPGRADE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|u| u.eq_ignore_ascii_case("websocket"));

    // Always validate Host header against DNS rebinding; enforce same-origin on WS upgrades.
    if let Err((code, msg)) = check_browser_origin_and_host(req.headers(), loopback_bind, is_ws) {
        return (
            code,
            Json(json!({ "ok": false, "error_type": "forbidden", "error": msg })),
        )
            .into_response();
    }

    let auth_header = req
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let x_token = req
        .headers()
        .get("x-imaginarium-token")
        .and_then(|v| v.to_str().ok());
    let query = req.uri().query();

    let presented = extract_presented_token(auth_header, x_token, query);

    if let Some(token) = presented {
        let identity = {
            let store = state.tokens.lock().await;
            match store.verify(&token) {
                Ok(id) => id,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "ok": false, "error_type": "db", "error": e.to_string() })),
                    )
                        .into_response();
                }
            }
        };
        if let Some(id) = identity {
            if !id.scope.allows(required) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "ok": false,
                        "error_type": "forbidden",
                        "error": "insufficient token scope"
                    })),
                )
                    .into_response();
            }
            if is_paid_upstream(req.method().as_str(), req.uri().path()) {
                if let (Some(lim), Some(key)) = (state.rate_limiter.as_ref(), id.rate_key()) {
                    if let Err(imaginarium_core::Error::RateLimit { retry_after_s }) =
                        lim.check(&key)
                    {
                        return rate_limit_response(retry_after_s);
                    }
                }
            }
            req.extensions_mut().insert(RequestAuth(id));
            return next.run(req).await;
        }
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "error_type": "unauthorized",
                "error": "invalid or missing token"
            })),
        )
            .into_response();
    }

    // Optional localhost bypass — explicit opt-in flag AND genuinely-loopback peer AND same-origin check.
    if state.allow_localhost_no_auth {
        let peer_is_loopback = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip().is_loopback())
            .unwrap_or(false);
        if peer_is_loopback {
            if let Err((code, msg)) =
                check_browser_origin_and_host(req.headers(), loopback_bind, true)
            {
                return (
                    code,
                    Json(json!({ "ok": false, "error_type": "forbidden", "error": msg })),
                )
                    .into_response();
            }
            req.extensions_mut().insert(RequestAuth(AuthIdentity {
                source: imaginarium_core::AuthSource::LocalhostBypass,
                label: "localhost".into(),
                scope: TokenScope::Admin,
                token_id: None,
            }));
            return next.run(req).await;
        }
    }

    // Optional private-LAN Screening Room bypass — explicit opt-in flag AND genuinely private
    // RFC1918 / loopback peer IP AND strictly limited to view + feedback routes AND same-origin check.
    if state.allow_lan_review_no_auth
        && is_lan_review_route(req.uri().path(), req.method().as_str())
    {
        let peer_is_private_lan = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| imaginarium_core::reviews::is_private_lan_ip(ci.0.ip()))
            .unwrap_or(false);
        if peer_is_private_lan {
            if let Err((code, msg)) =
                check_browser_origin_and_host(req.headers(), loopback_bind, true)
            {
                return (
                    code,
                    Json(json!({ "ok": false, "error_type": "forbidden", "error": msg })),
                )
                    .into_response();
            }
            req.extensions_mut().insert(RequestAuth(AuthIdentity {
                source: imaginarium_core::AuthSource::LocalhostBypass,
                label: "lan-screening".into(),
                scope: TokenScope::Read,
                token_id: None,
            }));
            return next.run(req).await;
        }
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(json!({
            "ok": false,
            "error_type": "unauthorized",
            "error": "invalid or missing token"
        })),
    )
        .into_response()
}

/// Routes reachable without a token from RFC1918 private LAN peers when
/// `--allow-lan-review-no-auth` is enabled. Strictly viewing & feedback only.
pub(crate) fn is_lan_review_route(path: &str, method: &str) -> bool {
    let is_get = method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD");
    let is_post = method.eq_ignore_ascii_case("POST");
    if path == "/v1/reviews" || path == "/v1/reviews/events" {
        return is_get;
    }
    if let Some(rest) = path.strip_prefix("/v1/reviews/") {
        if rest.is_empty() {
            return false;
        }
        // GET /v1/reviews/{id}
        if !rest.contains('/') {
            return is_get;
        }
        // POST /v1/reviews/{id}/decide
        if let Some(id_part) = rest.strip_suffix("/decide") {
            return is_post && !id_part.is_empty() && !id_part.contains('/');
        }
        // GET /v1/reviews/{id}/items/{index}/content
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() == 4 && parts[1] == "items" && parts[3] == "content" {
            return is_get && !parts[0].is_empty() && parts[2].parse::<usize>().is_ok();
        }
    }
    false
}

pub(crate) fn required_scope(path: &str, method: &str) -> TokenScope {
    if path.starts_with("/v1/tokens")
        || path.starts_with("/v1/audio-forge/clap/")
        || path == "/v1/audio-forge/plugins/scan"
        || path == "/v1/audio-forge/plugins/inspect"
        || path == "/v1/audio-forge/plugins/load"
    {
        return TokenScope::Admin;
    }
    // Live Audio/Visual Forge WebSockets allow Read tokens to subscribe passively (e.g. LAN TV Stage);
    // mutating frames (`command`, `audition`, `eval_wgsl`, `checkpoint`, `rollback`) enforce Write/Admin in-socket.
    if path.starts_with("/ws/audio/") || path.starts_with("/ws/visual/") {
        return TokenScope::Read;
    }
    if method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD") {
        return TokenScope::Read;
    }
    // Estimate, local DSP audio analysis, local Tier-0 video QA, and wait spend nothing and write nothing.
    // Paid VLM escalation inside /v1/videos/qa or semantic /v1/audio/analyze enforces Write in-handler.
    if path == "/v1/estimate"
        || path == "/v1/audio/analyze"
        || path == "/v1/videos/qa"
        || path.contains("/wait")
    {
        return TokenScope::Read;
    }
    TokenScope::Write
}

pub async fn health() -> impl IntoResponse {
    axum::Json(serde_json::json!({
        "ok": true,
        "product": PRODUCT,
        "version": VERSION,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_and_wait_are_read_and_plugins_are_admin() {
        assert_eq!(required_scope("/v1/estimate", "POST"), TokenScope::Read);
        assert_eq!(
            required_scope("/v1/audio/analyze", "POST"),
            TokenScope::Read
        );
        assert_eq!(required_scope("/v1/videos/qa", "POST"), TokenScope::Read);
        assert_eq!(
            required_scope("/v1/videos/extract-frame", "POST"),
            TokenScope::Write
        );
        assert_eq!(
            required_scope("/v1/jobs/abc/wait", "POST"),
            TokenScope::Read
        );
        assert_eq!(required_scope("/v1/jobs", "GET"), TokenScope::Read);
        assert_eq!(
            required_scope("/v1/images/generations", "POST"),
            TokenScope::Write
        );
        assert_eq!(required_scope("/v1/tokens", "POST"), TokenScope::Admin);
        assert_eq!(
            required_scope("/v1/audio-forge/plugins/load", "POST"),
            TokenScope::Admin
        );
        assert_eq!(
            required_scope("/v1/audio-forge/plugins/scan", "GET"),
            TokenScope::Admin
        );
        assert_eq!(required_scope("/ws/audio/01ABC", "GET"), TokenScope::Read);
        assert_eq!(required_scope("/ws/visual/01ABC", "GET"), TokenScope::Read);
    }

    #[test]
    fn host_and_origin_guards_block_dns_rebinding_and_cswsh() {
        let mut bad_host = HeaderMap::new();
        bad_host.insert(HOST, "attacker.evil.com:8791".parse().unwrap());
        assert!(check_browser_origin_and_host(&bad_host, true, false).is_err());
        assert!(check_browser_origin_and_host(&bad_host, false, false).is_err());

        let mut good_lan = HeaderMap::new();
        good_lan.insert(HOST, "192.168.0.138:8792".parse().unwrap());
        good_lan.insert(ORIGIN, "http://192.168.0.138:8792".parse().unwrap());
        assert!(check_browser_origin_and_host(&good_lan, false, true).is_ok());

        let mut cross_origin = HeaderMap::new();
        cross_origin.insert(HOST, "127.0.0.1:8792".parse().unwrap());
        cross_origin.insert(ORIGIN, "https://malicious.site".parse().unwrap());
        assert!(check_browser_origin_and_host(&cross_origin, true, true).is_err());

        let mut cross_site_sfs = HeaderMap::new();
        cross_site_sfs.insert(HOST, "127.0.0.1:8792".parse().unwrap());
        cross_site_sfs.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert!(check_browser_origin_and_host(&cross_site_sfs, true, true).is_err());
    }

    #[test]
    fn lan_review_route_allowlist_is_strictly_view_and_decide_only() {
        assert!(is_lan_review_route("/v1/reviews", "GET"));
        assert!(is_lan_review_route("/v1/reviews/events", "GET"));
        assert!(is_lan_review_route("/v1/reviews/01ABC", "GET"));
        assert!(is_lan_review_route(
            "/v1/reviews/01ABC/items/0/content",
            "GET"
        ));
        assert!(is_lan_review_route("/v1/reviews/01ABC/decide", "POST"));

        // Must NEVER bypass auth for mutations, generation, or admin routes
        assert!(!is_lan_review_route("/v1/reviews", "POST"));
        assert!(!is_lan_review_route("/v1/reviews/01ABC", "DELETE"));
        assert!(!is_lan_review_route("/v1/images/generations", "POST"));
        assert!(!is_lan_review_route("/v1/audio/music", "POST"));
        assert!(!is_lan_review_route("/v1/tokens", "GET"));
        assert!(!is_lan_review_route("/v1/models", "GET"));
        assert!(!is_lan_review_route("/v1/library/01ABC/content", "GET"));
        assert!(!is_lan_review_route("/ws/audio/01ABC", "GET"));
        assert!(!is_lan_review_route("/ws/visual/01ABC", "GET"));
    }
}
