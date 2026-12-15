//! Auth middleware — ApexOS agentd-compatible token gate.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::RETRY_AFTER;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use imaginarium_core::rate_limit::is_paid_upstream;
use imaginarium_core::tokens::{extract_presented_token, AuthIdentity, TokenScope};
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
#[allow(dead_code)] // reserved for handlers that need identity
pub struct RequestAuth(pub AuthIdentity);

pub async fn require_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let required = required_scope(req.uri().path(), req.method().as_str());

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
                    return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
                }
            }
        };
        if let Some(id) = identity {
            if !id.scope.allows(required) {
                return (StatusCode::FORBIDDEN, "insufficient token scope").into_response();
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
        return (StatusCode::UNAUTHORIZED, "invalid or missing token").into_response();
    }

    // Optional localhost bypass — explicit opt-in flag AND a genuinely-loopback peer.
    // The decision is gated on the REAL peer address (via `ConnectInfo`), not the
    // configured bind string, so it cannot be tricked by config and cannot fire for a
    // remote client. If `ConnectInfo` is absent (e.g. an embedder mounted `api_router`
    // without `into_make_service_with_connect_info`), the bypass fails closed.
    if state.allow_localhost_no_auth {
        let peer_is_loopback = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip().is_loopback())
            .unwrap_or(false);
        if peer_is_loopback {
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
    // RFC1918 / loopback peer IP AND strictly limited to view + feedback routes.
    // Never grants access to generation, craft, library write, or admin endpoints.
    if state.allow_lan_review_no_auth
        && is_lan_review_route(req.uri().path(), req.method().as_str())
    {
        let peer_is_private_lan = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| imaginarium_core::reviews::is_private_lan_ip(ci.0.ip()))
            .unwrap_or(false);
        if peer_is_private_lan {
            req.extensions_mut().insert(RequestAuth(AuthIdentity {
                source: imaginarium_core::AuthSource::LocalhostBypass,
                label: "lan-screening".into(),
                scope: TokenScope::Read,
                token_id: None,
            }));
            return next.run(req).await;
        }
    }

    (StatusCode::UNAUTHORIZED, "invalid or missing token").into_response()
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

fn required_scope(path: &str, method: &str) -> TokenScope {
    if path.starts_with("/v1/tokens") {
        return TokenScope::Admin;
    }
    // Live Audio/Visual Forge WebSockets accept mutating commands, so GET upgrade requires Write.
    if path.starts_with("/ws/audio/") || path.starts_with("/ws/visual/") {
        return TokenScope::Write;
    }
    if method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD") {
        return TokenScope::Read;
    }
    // Estimate, audio analysis, local video QA, and wait spend nothing and write nothing —
    // same as GET /v1/jobs/{id} polling — so a Read token can call them.
    // (Paid VLM escalation inside /v1/videos/qa or semantic /v1/audio/analyze enforces Write in-handler.)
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
    fn estimate_and_wait_are_read() {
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
        assert_eq!(required_scope("/ws/audio/01ABC", "GET"), TokenScope::Write);
        assert_eq!(required_scope("/ws/visual/01ABC", "GET"), TokenScope::Write);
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
