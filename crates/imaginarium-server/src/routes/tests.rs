use super::{craft_reviews::*, media_jobs::*, *};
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

    // 5. Video-Forge G1 & D6 confinement: bare host paths & LoRA path traversal -> 400 BAD_REQUEST
    let req_vfc = Request::builder()
        .method("POST")
        .uri("/v1/video-forge/projects")
        .header("authorization", format!("Bearer {write_tok}"))
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"name":"Leak","sources":[{"anchor_media":"/etc/passwd"}]}"#,
        ))
        .unwrap();
    let res_vfc = app.clone().oneshot(req_vfc).await.unwrap();
    assert_eq!(res_vfc.status(), StatusCode::BAD_REQUEST);

    let req_lora_esc = Request::builder()
        .method("POST")
        .uri("/v1/video-forge/loras/inspect")
        .header("authorization", format!("Bearer {write_tok}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"filename":"../escape.safetensors"}"#))
        .unwrap();
    let res_lora_esc = app.clone().oneshot(req_lora_esc).await.unwrap();
    assert_eq!(res_lora_esc.status(), StatusCode::BAD_REQUEST);

    // 6. DNS rebinding Host header -> 403 FORBIDDEN (C-03 fix!)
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

#[test]
fn openapi_v1_yaml_covers_all_99_shipped_route_operations() {
    use std::collections::BTreeSet;

    fn canonical_path(p: &str) -> String {
        let mut out = String::new();
        let mut in_param = false;
        for ch in p.chars() {
            if ch == '{' {
                in_param = true;
                out.push_str("{*}");
            } else if ch == '}' {
                in_param = false;
            } else if !in_param {
                out.push(ch);
            }
        }
        out
    }

    let mod_src = include_str!("mod.rs");
    let mut router_ops: BTreeSet<(String, String)> = BTreeSet::new();
    let mut rest = mod_src;
    while let Some(pos) = rest.find(".route(") {
        rest = &rest[pos + 7..];
        let q1 = rest.find('"').expect("route path open quote");
        let after_q1 = &rest[q1 + 1..];
        let q2 = after_q1.find('"').expect("route path close quote");
        let raw_path = &after_q1[..q2];
        let after_path = &after_q1[q2 + 1..];
        let end_stmt = after_path
            .find(".route(")
            .or_else(|| after_path.find(".route_layer("))
            .unwrap_or_else(|| after_path.find('}').unwrap_or(after_path.len()));
        let chain = &after_path[..end_stmt];
        let chain_nospace: String = chain.chars().filter(|c| !c.is_whitespace()).collect();
        for m in ["get", "post", "delete", "put", "patch"] {
            let pat1 = format!(",{m}(");
            let pat2 = format!(".{m}(");
            if chain_nospace.contains(&pat1) || chain_nospace.contains(&pat2) {
                router_ops.insert((canonical_path(raw_path), m.to_string()));
            }
        }
    }
    assert_eq!(
        router_ops.len(),
        117,
        "expected 117 HTTP/SSE/WS route operations, found {}",
        router_ops.len()
    );

    let yaml = include_str!("../../../../openapi/imaginarium-v1.yaml");
    let paths_idx = yaml
        .find("\npaths:\n")
        .expect("paths: root in openapi yaml");
    let paths_sec = &yaml[paths_idx + 8..];
    let mut openapi_ops: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cur_path: Option<String> = None;
    for line in paths_sec.lines() {
        if let Some(rest_p) = line.strip_prefix("  /") {
            if let Some(raw_p) = rest_p.trim().strip_suffix(':') {
                cur_path = Some(canonical_path(&format!("/{raw_p}")));
            }
        } else if let Some(ref cp) = cur_path {
            for m in ["get", "post", "delete", "put", "patch"] {
                if line.trim_end() == format!("    {m}:") {
                    openapi_ops.insert((cp.clone(), m.to_string()));
                }
            }
        }
    }

    let missing: Vec<_> = router_ops.difference(&openapi_ops).collect();
    let extra: Vec<_> = openapi_ops.difference(&router_ops).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "OpenAPI v1 route drift! missing_from_openapi={missing:?}, extra_in_openapi={extra:?}"
    );
}
