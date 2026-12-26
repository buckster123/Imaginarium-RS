//! JSON-RPC dispatch.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::backend::Backend;
use crate::tools;

pub fn handle_initialize(req: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": req["id"],
        "result": {
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "imaginarium-mcp",
                "version": env!("CARGO_PKG_VERSION")
            }
        }
    })
}

pub fn tools_list(req: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": req["id"],
        "result": { "tools": tools::all_tool_schemas() }
    })
}

pub fn method_not_found(req: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": req["id"],
        "error": { "code": -32601, "message": "method not found" }
    })
}

pub fn parse_error() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": null,
        "error": { "code": -32700, "message": "parse error" }
    })
}

pub fn oversized_error(id: Option<Value>, bytes: u64) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "error": {
            "code": -32600,
            "message": format!("JSON-RPC frame exceeded 16 MiB cap ({bytes} bytes)")
        }
    })
}

fn classify_anyhow_error_type(err: &anyhow::Error) -> &'static str {
    if let Some(core_err) = err.downcast_ref::<imaginarium_core::Error>() {
        return core_err.error_type_slug();
    }
    let msg = err.to_string().to_ascii_lowercase();
    if msg.contains("spend limit") || msg.contains("exceeds max_usd") {
        "spend_limit"
    } else if msg.contains("rate limit") || msg.contains("429") {
        "rate_limit"
    } else if msg.contains("missing credential") || msg.contains("api_key") {
        "missing_credential"
    } else if msg.contains("forbidden") || msg.contains("403") {
        "forbidden"
    } else if msg.contains("not found") || msg.contains("404") {
        "not_found"
    } else if msg.contains("timed out") || msg.contains("timeout") {
        "timeout"
    } else if msg.contains("invalid") || msg.contains("required") || msg.contains("unknown") {
        "invalid_mode"
    } else if msg.contains("upstream") || msg.contains("proxy http") {
        "upstream"
    } else {
        "internal"
    }
}

pub async fn dispatch_tool(msg: Value, backend: Arc<dyn Backend>) -> Value {
    let id = msg["id"].clone();
    let params = &msg["params"];
    let name = params["name"].as_str().unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or(json!({}));

    if name.is_empty() {
        return json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32602, "message": "missing params.name in tools/call" }
        });
    }

    let result = route(name, &args, backend).await;
    match result {
        Ok(v) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "content": [{ "type": "text", "text": v.to_string() }]
            }
        }),
        Err(e) => {
            let msg_str = e.to_string();
            if msg_str.starts_with("unknown tool:") {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32602, "message": msg_str }
                });
            }
            // Per MCP 2024-11-05 specification (`MCP-04`), tool execution errors return
            // `result.isError = true` with structured JSON text so agent tool loops can
            // inspect `error_type` and self-heal instead of aborting on JSON-RPC `-32000`.
            let err_type = classify_anyhow_error_type(&e);
            let payload = json!({
                "ok": false,
                "error": msg_str,
                "error_type": err_type,
            });
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "isError": true,
                    "content": [{ "type": "text", "text": payload.to_string() }]
                }
            })
        }
    }
}

async fn route(name: &str, args: &Value, backend: Arc<dyn Backend>) -> anyhow::Result<Value> {
    match name {
        "imaginarium_models" => backend.models(args["license_tier"].as_str()).await,
        "imaginarium_estimate" => {
            let kind = args["kind"].as_str().unwrap_or("image");
            let model = args["model"].as_str();
            let n = crate::args::u32_or(args, "n", 1)?;
            let default_dur = match kind {
                "music" => 180,
                "sfx" => 5,
                _ => 8,
            };
            let duration = crate::args::u32_or(args, "duration", default_dur)?;
            let chars = crate::args::optional_u32(args, "chars")?.map(|c| c as usize);
            let resolution = args["resolution"].as_str();
            backend
                .estimate(kind, model, n, duration, chars, resolution)
                .await
        }
        "imaginarium_image_generate" => backend.image_generate(args).await,
        "imaginarium_image_edit" => backend.image_edit(args).await,
        "imaginarium_image_decompose" => backend.image_decompose(args).await,
        "imaginarium_image_upscale" => backend.image_upscale(args).await,
        "imaginarium_video_generate" => backend.video_generate(args).await,
        "imaginarium_video_edit" => backend.video_edit(args).await,
        "imaginarium_video_extend" => backend.video_extend(args).await,
        "imaginarium_craft_video" => backend.craft_video(args).await,
        "imaginarium_craft_blender" => backend.craft_blender(args).await,
        "imaginarium_craft_svg" => backend.craft_svg(args).await,
        "imaginarium_import_media" => backend.import_media(args).await,
        "imaginarium_speech_generate" => backend.speech_generate(args).await,
        "imaginarium_music_generate" => backend.music_generate(args).await,
        "imaginarium_sfx_generate" => backend.sfx_generate(args).await,
        "imaginarium_analyze_audio" => backend.analyze_audio(args).await,
        "imaginarium_slice_audio" => backend.slice_audio(args).await,
        "imaginarium_extract_frame" => backend.extract_frame(args).await,
        "imaginarium_video_qa" => backend.video_qa(args).await,
        "imaginarium_job_status" => {
            let job_id = args["job_id"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("job_id required"))?;
            backend.job_status(job_id).await
        }
        "imaginarium_job_wait" => {
            let job_id = args["job_id"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("job_id required"))?;
            backend.job_wait(job_id).await
        }
        "imaginarium_jobs_list" => {
            let limit = crate::args::u32_or(args, "limit", 20)? as usize;
            backend.jobs_list(limit).await
        }
        "imaginarium_review_create" => backend.review_create(args).await,
        "imaginarium_review_wait" => backend.review_wait(args).await,
        "imaginarium_forge_project" => backend.forge_project(args).await,
        "imaginarium_forge_command" => backend.forge_command(args).await,
        "imaginarium_forge_checkpoint" => backend.forge_checkpoint(args).await,
        "imaginarium_forge_render" => backend.forge_render(args).await,
        "imaginarium_forge_analyze" => backend.forge_analyze(args).await,
        "imaginarium_forge_audition" => backend.forge_audition(args).await,
        "imaginarium_forge_sample" => backend.forge_sample(args).await,
        "imaginarium_forge_synth" => backend.forge_synth(args).await,
        "imaginarium_forge_clap" => backend.forge_clap(args).await,
        "imaginarium_forge_plugin_scan" => backend.forge_plugin_scan(args).await,
        "imaginarium_forge_plugin_load" => backend.forge_plugin_load(args).await,
        "imaginarium_forge_plugin_inspect" => backend.forge_plugin_inspect(args).await,
        "imaginarium_forge_plugin_set" => backend.forge_plugin_set(args).await,
        "imaginarium_forge_evolve" => backend.forge_evolve(args).await,
        "imaginarium_forge_chimera" => backend.forge_chimera(args).await,
        "imaginarium_forge_compare" => backend.forge_compare(args).await,
        "imaginarium_forge_events" => backend.forge_events(args).await,
        "imaginarium_visual_project" => backend.visual_project(args).await,
        "imaginarium_visual_command" => backend.visual_command(args).await,
        "imaginarium_visual_checkpoint" => backend.visual_checkpoint(args).await,
        "imaginarium_visual_eval_wgsl" => backend.visual_eval_wgsl(args).await,
        "imaginarium_visual_capture" => backend.visual_capture(args).await,
        "imaginarium_visual_render" => backend.visual_render(args).await,
        "imaginarium_visual_events" => backend.visual_events(args).await,
        "imaginarium_visual_isf" => backend.visual_isf(args).await,
        "imaginarium_visual_evolve" => backend.visual_evolve(args).await,
        "imaginarium_visual_io" => backend.visual_io(args).await,
        "imaginarium_video_forge" => backend.video_forge(args).await,
        other => Err(anyhow::anyhow!("unknown tool: {other}")),
    }
}
