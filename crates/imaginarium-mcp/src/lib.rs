//! Imaginarium MCP library — stdio JSON-RPC (Cerebro/ApexOS wire format).
#![recursion_limit = "256"]

mod args;
mod backend;
mod dispatch;
mod tools;
mod transport;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use imaginarium_core::config::Config;
use tracing::info;

use backend::{Backend, LocalBackend, ProxyBackend};
use transport::{Frame, StdioTransport};

/// Runtime options for `imaginarium-mcp` (both standalone binary and `imaginarium mcp`).
#[derive(Debug, Clone, Default)]
pub struct McpRunOptions {
    pub proxy_url: Option<String>,
    pub config_path: Option<PathBuf>,
    pub data_home: Option<PathBuf>,
}

/// Run MCP stdio server until stdin closes (backwards-compatible wrapper).
pub async fn run(proxy_url: Option<String>) -> Result<()> {
    run_with_options(McpRunOptions {
        proxy_url,
        config_path: None,
        data_home: None,
    })
    .await
}

/// Run MCP stdio server with explicit config/data-home overrides (zero `std::env::set_var` UB).
pub async fn run_with_options(opts: McpRunOptions) -> Result<()> {
    let proxy_url = opts
        .proxy_url
        .or_else(|| std::env::var("IMAGINARIUM_URL").ok())
        .filter(|s| !s.trim().is_empty());

    let backend: Arc<dyn Backend> = if let Some(url) = proxy_url {
        let token = std::env::var("IMAGINARIUM_TOKEN")
            .context("IMAGINARIUM_TOKEN required when using proxy/URL mode")?;
        info!(%url, "imaginarium-mcp proxy mode");
        Arc::new(ProxyBackend::new(&url, &token))
    } else {
        let cfg =
            Config::load_with_overrides(opts.config_path.as_deref(), opts.data_home.as_deref())
                .map_err(|e| anyhow::anyhow!(e))?;
        info!(data = %cfg.data_home.display(), "imaginarium-mcp local mode");
        Arc::new(LocalBackend::new(cfg)?)
    };

    let mut transport = StdioTransport::new();
    let mut initialized = false;

    loop {
        let msg = match transport.read().await {
            Err(e) => {
                tracing::error!("transport IO: {e}");
                break;
            }
            Ok(Frame::Eof) => {
                if !initialized {
                    info!("stdin closed before initialize");
                }
                break;
            }
            Ok(Frame::ParseError(e)) => {
                tracing::warn!("malformed frame: {e}");
                transport.write(&dispatch::parse_error()).await?;
                continue;
            }
            Ok(Frame::Oversized { bytes, id }) => {
                tracing::warn!("oversized frame ({bytes} bytes)");
                transport
                    .write(&dispatch::oversized_error(id, bytes))
                    .await?;
                continue;
            }
            Ok(Frame::Value(v)) => v,
        };

        let is_notification = msg["id"].is_null()
            || msg["method"]
                .as_str()
                .map(|m| m.starts_with("notifications/"))
                .unwrap_or(false);
        if is_notification {
            continue;
        }

        let method = msg["method"].as_str().unwrap_or("");
        match method {
            "initialize" => {
                initialized = true;
                transport.write(&dispatch::handle_initialize(&msg)).await?;
            }
            "ping" => {
                transport
                    .write(&serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": msg["id"],
                        "result": {}
                    }))
                    .await?;
            }
            _ if !initialized => {
                transport.write(&dispatch::method_not_found(&msg)).await?;
            }
            "tools/list" => {
                transport.write(&dispatch::tools_list(&msg)).await?;
            }
            "tools/call" => {
                // Don't hold the stdio loop on a long video wait — hosts send
                // ping / tools/list while a generate is in flight.
                let backend = Arc::clone(&backend);
                let writer = transport.writer();
                tokio::spawn(async move {
                    let resp = dispatch::dispatch_tool(msg, backend).await;
                    if let Err(e) = writer.write(&resp).await {
                        tracing::error!("mcp write after tools/call: {e}");
                    }
                });
            }
            _ => {
                transport.write(&dispatch::method_not_found(&msg)).await?;
            }
        }
    }

    info!("imaginarium-mcp exiting");
    Ok(())
}

/// Parse `--proxy URL`, `--config PATH`, and `--data-home PATH` from argv (for standalone `imaginarium-mcp`).
pub fn parse_mcp_cli_args(args: &[String]) -> McpRunOptions {
    let mut opts = McpRunOptions::default();
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--proxy" || a == "-p" {
            opts.proxy_url = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        if let Some(rest) = a.strip_prefix("--proxy=") {
            opts.proxy_url = Some(rest.to_string());
            i += 1;
            continue;
        }
        if a == "--config" {
            opts.config_path = args.get(i + 1).map(PathBuf::from);
            i += 2;
            continue;
        }
        if let Some(rest) = a.strip_prefix("--config=") {
            opts.config_path = Some(PathBuf::from(rest));
            i += 1;
            continue;
        }
        if a == "--data-home" {
            opts.data_home = args.get(i + 1).map(PathBuf::from);
            i += 2;
            continue;
        }
        if let Some(rest) = a.strip_prefix("--data-home=") {
            opts.data_home = Some(PathBuf::from(rest));
            i += 1;
            continue;
        }
        i += 1;
    }
    opts
}

/// Parse `--proxy URL` from argv (backwards-compatible helper).
pub fn proxy_from_args(args: &[String]) -> Option<String> {
    parse_mcp_cli_args(args).proxy_url
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn initialize_schema() {
        let req = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
        let resp = dispatch::handle_initialize(&req);
        assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(resp["result"]["serverInfo"]["name"], "imaginarium-mcp");
    }

    #[test]
    fn tools_list_has_core_surface() {
        let req = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"});
        let resp = dispatch::tools_list(&req);
        let tools = resp["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"imaginarium_image_generate"));
        assert!(names.contains(&"imaginarium_image_decompose"));
        assert!(names.contains(&"imaginarium_image_upscale"));
        assert!(names.contains(&"imaginarium_video_generate"));
        assert!(names.contains(&"imaginarium_job_wait"));
        assert!(names.contains(&"imaginarium_import_media"));
        assert!(names.contains(&"imaginarium_analyze_audio"));
        assert!(names.contains(&"imaginarium_slice_audio"));
        assert!(names.contains(&"imaginarium_extract_frame"));
        assert!(names.contains(&"imaginarium_music_generate"));
        assert!(names.contains(&"imaginarium_sfx_generate"));
        assert!(names.contains(&"imaginarium_video_forge"));
        assert_eq!(names.len(), 53);
    }

    #[test]
    fn proxy_and_override_arg_parse() {
        let args = vec![
            "imaginarium-mcp".into(),
            "--proxy".into(),
            "http://x:8791".into(),
            "--config".into(),
            "/tmp/cfg.toml".into(),
            "--data-home=/tmp/img-home".into(),
        ];
        let opts = parse_mcp_cli_args(&args);
        assert_eq!(opts.proxy_url.as_deref(), Some("http://x:8791"));
        assert_eq!(opts.config_path, Some(PathBuf::from("/tmp/cfg.toml")));
        assert_eq!(opts.data_home, Some(PathBuf::from("/tmp/img-home")));
    }

    #[tokio::test]
    async fn tool_execution_error_returns_mcp_is_error_and_estimate_supports_audio_kinds() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "imaginarium-mcp-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let cfg = Config::load_with_overrides(None, Some(&tmp_dir)).unwrap();
        let backend: Arc<dyn Backend> = Arc::new(LocalBackend::new(cfg).unwrap());

        // 1. Tool execution failure returns MCP `result.isError = true` + `error_type` (`MCP-04`)
        let err_resp = dispatch::dispatch_tool(
            json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "imaginarium_job_status",
                    "arguments": { "job_id": "nonexistent_job_id_000" }
                }
            }),
            Arc::clone(&backend),
        )
        .await;
        assert!(err_resp.get("error").is_none());
        assert_eq!(err_resp["result"]["isError"], json!(true));
        let err_body: serde_json::Value =
            serde_json::from_str(err_resp["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(err_body["ok"], json!(false));
        assert!(err_body["error_type"].as_str().is_some());

        // 2. Unknown tool still returns JSON-RPC `-32602`
        let unk_resp = dispatch::dispatch_tool(
            json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/call",
                "params": {
                    "name": "imaginarium_nonexistent_tool",
                    "arguments": {}
                }
            }),
            Arc::clone(&backend),
        )
        .await;
        assert_eq!(unk_resp["error"]["code"], json!(-32602));

        // 3. `imaginarium_estimate` supports music, sfx, and speech (`MCP-05`)
        for (kind, model) in [
            ("music", "lyria-4"),
            ("sfx", "stable-audio-3-small-sfx"),
            ("speech", "grok-tts"),
        ] {
            let est_resp = dispatch::dispatch_tool(
                json!({
                    "jsonrpc": "2.0",
                    "id": 13,
                    "method": "tools/call",
                    "params": {
                        "name": "imaginarium_estimate",
                        "arguments": { "kind": kind, "model": model, "chars": 250 }
                    }
                }),
                Arc::clone(&backend),
            )
            .await;
            assert!(est_resp["result"]["isError"].is_null());
            let body: serde_json::Value =
                serde_json::from_str(est_resp["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            assert_eq!(body["model"], json!(model));
            assert!(body["estimated_usd"].as_f64().is_some());
        }

        // 4. `imaginarium_video_forge` smoke test + `G1`/`D6` confinement checks
        let plan_resp = dispatch::dispatch_tool(
            json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "tools/call",
                "params": {
                    "name": "imaginarium_video_forge",
                    "arguments": {
                        "action": "timeline_plan",
                        "anchor_count": 3,
                        "window_frames": 124,
                        "context_frames": 22,
                        "loop_all": true,
                        "sigma_preset": "t2v_balanced_7"
                    }
                }
            }),
            Arc::clone(&backend),
        )
        .await;
        assert!(plan_resp["result"]["isError"].is_null());
        let plan_body: serde_json::Value =
            serde_json::from_str(plan_resp["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(plan_body["ok"], json!(true));
        assert_eq!(plan_body["plan"]["cycle_count"], json!(3));
        assert!(plan_body["sigma_schedule"]["video_sigmas"].is_array());

        let create_resp = dispatch::dispatch_tool(
            json!({
                "jsonrpc": "2.0",
                "id": 15,
                "method": "tools/call",
                "params": {
                    "name": "imaginarium_video_forge",
                    "arguments": {
                        "action": "project_create",
                        "name": "MCP Chain Smoke",
                        "sources": [
                            { "label": "S0", "prompt": "Neon alley" },
                            { "label": "S1", "prompt": "Rainy rooftop" }
                        ]
                    }
                }
            }),
            Arc::clone(&backend),
        )
        .await;
        assert!(create_resp["result"]["isError"].is_null());
        let create_body: serde_json::Value = serde_json::from_str(
            create_resp["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let pid = create_body["project"]["id"].as_str().unwrap().to_string();
        assert_eq!(
            create_body["project"]["bridges"].as_array().unwrap().len(),
            1
        );

        let reroll_resp = dispatch::dispatch_tool(
            json!({
                "jsonrpc": "2.0",
                "id": 16,
                "method": "tools/call",
                "params": {
                    "name": "imaginarium_video_forge",
                    "arguments": {
                        "action": "project_reroll",
                        "project_id": pid,
                        "timeline_notes": [{ "timestamp_s": 0.5, "note": "sharper neon reflections" }]
                    }
                }
            }),
            Arc::clone(&backend),
        )
        .await;
        assert!(reroll_resp["result"]["isError"].is_null());

        // D6 traversal rejection on LoRA inspect
        let lora_escape = dispatch::dispatch_tool(
            json!({
                "jsonrpc": "2.0",
                "id": 17,
                "method": "tools/call",
                "params": {
                    "name": "imaginarium_video_forge",
                    "arguments": {
                        "action": "lora_inspect",
                        "filename": "../escape.safetensors"
                    }
                }
            }),
            Arc::clone(&backend),
        )
        .await;
        assert_eq!(lora_escape["result"]["isError"], json!(true));

        // G1 bare host path rejection on project_create
        let host_path_escape = dispatch::dispatch_tool(
            json!({
                "jsonrpc": "2.0",
                "id": 18,
                "method": "tools/call",
                "params": {
                    "name": "imaginarium_video_forge",
                    "arguments": {
                        "action": "project_create",
                        "name": "Bad Path",
                        "sources": [{ "anchor_media": "/etc/passwd" }]
                    }
                }
            }),
            Arc::clone(&backend),
        )
        .await;
        assert_eq!(host_path_escape["result"]["isError"], json!(true));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
