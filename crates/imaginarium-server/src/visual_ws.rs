//! Full-Duplex Multiplayer WebSocket Hub for Imaginarium Visual Forge Mk2 (`GET /ws/visual/{id}`).
//!
//! Bidirectional JSON frames:
//! - Client -> Server:
//!   - `{ "type": "command", "actor": "human"|"agent", "commands": [...], "req_id"?: "..." }`
//!   - `{ "type": "eval_wgsl", "layer_id"?: "bg", "code": "...", "entry_point"?: "fs_main", "feedback_taps"?: 1, "actor"?: "human", "req_id"?: "..." }`
//!   - `{ "type": "checkpoint", "label": "...", "req_id"?: "..." }`
//!   - `{ "type": "rollback", "checkpoint_id": "...", "req_id"?: "..." }`
//!   - `{ "type": "refresh" }`
//!   - `{ "type": "ping" }`
//! - Server -> Client:
//!   - `{ "type": "snapshot", "project_id", "project", "presets", "checkpoints", "events", "shader_bundle" }`
//!   - `{ "type": "state_delta", "project_id", "actor", "project", "checkpoints", "events", "outcomes", "shader_bundle" }`
//!   - `{ "type": "eval_result", "req_id"?, "eval", "shader_bundle"? }`
//!   - `{ "type": "ack", "req_id"?, "ok": true, "outcomes"?, "project"? }`
//!   - `{ "type": "error", "req_id"?, "error": "..." }`

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use imaginarium_core::audio_core::Actor;
use imaginarium_core::tokens::TokenScope;
use imaginarium_core::visual_core::{VisualCommand, VisualProject};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::RequestAuth;
use crate::AppState;

/// Broadcast message forwarded to all WebSocket subscribers watching a visual `project_id`.
#[derive(Debug, Clone)]
pub struct VisualWsBroadcast {
    pub project_id: String,
    pub payload: String,
}

/// Broadcast a pre-serialized JSON frame to all subscribers watching `project_id`.
pub fn broadcast_visual_frame(state: &AppState, project_id: &str, frame: Value) {
    if state.visual_tx.receiver_count() == 0 {
        return;
    }
    if let Ok(payload) = serde_json::to_string(&frame) {
        let _ = state.visual_tx.send(VisualWsBroadcast {
            project_id: project_id.to_string(),
            payload,
        });
    }
}

/// Broadcast a fresh full project delta + dual-backend `shader_bundle` (WGSL + GLSL ES 3.00)
/// to every connected VJ Control Deck and fullscreen LAN TV Stage.
pub fn broadcast_visual_project_delta(
    state: &AppState,
    project_id: &str,
    actor: &str,
    project: &VisualProject,
    outcomes: Value,
) {
    if state.visual_tx.receiver_count() == 0 {
        return;
    }
    let checkpoints =
        imaginarium_core::visual_checkpoint_list(&state.cfg, project_id).unwrap_or_default();
    let events = imaginarium_core::visual_read_events(&state.cfg, project_id, false, false)
        .unwrap_or_default();
    let tail_events: Vec<_> = events.into_iter().rev().take(40).collect();
    let shader_bundle = imaginarium_core::visual_project_shader_bundle_for(project).ok();
    broadcast_visual_frame(
        state,
        project_id,
        json!({
            "type": "state_delta",
            "project_id": project_id,
            "actor": actor,
            "project": project,
            "checkpoints": checkpoints,
            "events": tail_events,
            "outcomes": outcomes,
            "shader_bundle": shader_bundle,
        }),
    );
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientVisualWsMsg {
    Command {
        #[serde(default = "default_human_actor")]
        actor: Actor,
        commands: Vec<VisualCommand>,
        #[serde(default)]
        req_id: Option<String>,
    },
    EvalWgsl {
        #[serde(default = "default_bg_layer")]
        layer_id: String,
        code: String,
        #[serde(default = "default_fs_main")]
        entry_point: String,
        #[serde(default = "default_fb_taps")]
        feedback_taps: u8,
        #[serde(default = "default_human_actor")]
        actor: Actor,
        #[serde(default)]
        req_id: Option<String>,
    },
    Checkpoint {
        #[serde(default = "default_chk_label")]
        label: String,
        #[serde(default)]
        req_id: Option<String>,
    },
    Rollback {
        checkpoint_id: String,
        #[serde(default)]
        req_id: Option<String>,
    },
    Refresh,
    Ping,
}

fn default_human_actor() -> Actor {
    Actor::Human
}

fn default_bg_layer() -> String {
    "bg".to_string()
}

fn default_fs_main() -> String {
    "fs_main".to_string()
}

fn default_fb_taps() -> u8 {
    1
}

fn default_chk_label() -> String {
    "vj snapshot".to_string()
}

/// WebSocket upgrade route: `GET /ws/visual/{id}` (`Read` for passive LAN TV Stage, `Write` for VJ Deck mutations).
pub async fn ws_visual_forge(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    auth: Option<axum::Extension<RequestAuth>>,
) -> Response {
    let scope = auth
        .map(|axum::Extension(a)| a.0.scope)
        .unwrap_or(TokenScope::Read);
    ws.on_upgrade(move |socket| handle_visual_socket(socket, state, project_id, scope))
}

fn build_snapshot_frame(state: &AppState, project_id: &str) -> Result<String, String> {
    let project =
        imaginarium_core::visual_get_project(&state.cfg, project_id).map_err(|e| e.to_string())?;
    let presets = imaginarium_core::visual_list_presets();
    let anatomy = imaginarium_core::visual_list_anatomy_presets();
    let isf = imaginarium_core::visual_list_isf_shaders();
    let checkpoints =
        imaginarium_core::visual_checkpoint_list(&state.cfg, project_id).unwrap_or_default();
    let events = imaginarium_core::visual_read_events(&state.cfg, project_id, false, false)
        .unwrap_or_default();
    let tail_events: Vec<_> = events.into_iter().rev().take(40).collect();
    let shader_bundle = imaginarium_core::visual_project_shader_bundle_for(&project).ok();
    let val = json!({
        "type": "snapshot",
        "project_id": project_id,
        "project": project,
        "presets": presets,
        "anatomy": anatomy,
        "isf": isf,
        "checkpoints": checkpoints,
        "events": tail_events,
        "shader_bundle": shader_bundle,
    });
    serde_json::to_string(&val).map_err(|e| e.to_string())
}

async fn handle_visual_socket(
    socket: WebSocket,
    state: AppState,
    project_id: String,
    scope: TokenScope,
) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut bcast_rx = state.visual_tx.subscribe();

    // Send initial full snapshot right on connect
    let init_res = {
        let st = state.clone();
        let pid = project_id.clone();
        tokio::task::spawn_blocking(move || build_snapshot_frame(&st, &pid)).await
    };
    match init_res {
        Ok(Ok(txt)) => {
            if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                return;
            }
        }
        Ok(Err(err)) => {
            let msg = json!({ "type": "error", "error": err }).to_string();
            let _ = ws_tx.send(Message::Text(msg.into())).await;
            return;
        }
        Err(err) => {
            let msg = json!({ "type": "error", "error": err.to_string() }).to_string();
            let _ = ws_tx.send(Message::Text(msg.into())).await;
            return;
        }
    }

    loop {
        tokio::select! {
            bcast = bcast_rx.recv() => {
                match bcast {
                    Ok(msg) if msg.project_id == project_id => {
                        if ws_tx.send(Message::Text(msg.payload.into())).await.is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let st = state.clone();
                        let pid = project_id.clone();
                        if let Ok(Ok(txt)) = tokio::task::spawn_blocking(move || build_snapshot_frame(&st, &pid)).await {
                            if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = ws_rx.next() => {
                let Some(Ok(frame)) = incoming else {
                    break;
                };
                match frame {
                    Message::Close(_) => break,
                    Message::Ping(p) => {
                        if ws_tx.send(Message::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    Message::Text(txt) => {
                        let reply = handle_client_text(&state, &project_id, &txt, scope).await;
                        if let Some(reply_str) = reply {
                            if ws_tx.send(Message::Text(reply_str.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn handle_client_text(
    state: &AppState,
    project_id: &str,
    txt: &str,
    scope: TokenScope,
) -> Option<String> {
    let parsed: ClientVisualWsMsg = match serde_json::from_str(txt) {
        Ok(m) => m,
        Err(e) => {
            return Some(
                json!({ "type": "error", "error": format!("invalid ws json: {e}") }).to_string(),
            );
        }
    };

    if !matches!(parsed, ClientVisualWsMsg::Ping | ClientVisualWsMsg::Refresh)
        && !scope.allows(TokenScope::Write)
    {
        return Some(
            json!({
                "type": "error",
                "error": "insufficient token scope: write scope required for Visual Forge mutations"
            })
            .to_string(),
        );
    }
    if let ClientVisualWsMsg::Command {
        ref commands,
        ref req_id,
        ..
    } = parsed
    {
        if let Err(msg) = crate::routes::validate_remote_visual_commands(state, commands) {
            return Some(json!({ "type": "error", "req_id": req_id, "error": msg }).to_string());
        }
    }

    match parsed {
        ClientVisualWsMsg::Ping => Some(json!({ "type": "pong" }).to_string()),
        ClientVisualWsMsg::Refresh => {
            let st = state.clone();
            let pid = project_id.to_string();
            match tokio::task::spawn_blocking(move || build_snapshot_frame(&st, &pid)).await {
                Ok(Ok(snap)) => Some(snap),
                Ok(Err(e)) => Some(json!({ "type": "error", "error": e }).to_string()),
                Err(e) => Some(json!({ "type": "error", "error": e.to_string() }).to_string()),
            }
        }
        ClientVisualWsMsg::Command {
            actor,
            commands,
            req_id,
        } => {
            let st = state.clone();
            let pid = project_id.to_string();
            let res = tokio::task::spawn_blocking(move || {
                imaginarium_core::visual_apply_commands(&st.cfg, &pid, actor, &commands)
            })
            .await;
            match res {
                Ok(Ok(out)) => {
                    let actor_str = match actor {
                        Actor::Human => "human",
                        Actor::Agent => "agent",
                    };
                    broadcast_visual_project_delta(
                        state,
                        project_id,
                        actor_str,
                        &out.project,
                        json!(out.outcomes),
                    );
                    Some(
                        json!({
                            "type": "ack",
                            "req_id": req_id,
                            "ok": true,
                            "applied_count": out.applied_count,
                            "rejected_count": out.rejected_count,
                            "outcomes": out.outcomes,
                            "project": out.project,
                        })
                        .to_string(),
                    )
                }
                Ok(Err(e)) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
                Err(e) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
            }
        }
        ClientVisualWsMsg::EvalWgsl {
            layer_id,
            code,
            entry_point,
            feedback_taps,
            actor,
            req_id,
        } => {
            let st = state.clone();
            let pid = project_id.to_string();
            let res = tokio::task::spawn_blocking(move || {
                let eval = imaginarium_core::visual_eval_wgsl_on_layer(
                    &st.cfg,
                    &pid,
                    &layer_id,
                    &code,
                    &entry_point,
                    feedback_taps,
                    actor,
                )?;
                let proj = imaginarium_core::visual_get_project(&st.cfg, &pid)?;
                let bundle = imaginarium_core::visual_project_shader_bundle_for(&proj).ok();
                Ok::<_, imaginarium_core::Error>((eval, proj, bundle))
            })
            .await;
            match res {
                Ok(Ok((eval, proj, bundle))) => {
                    if eval.compiled {
                        let actor_str = match actor {
                            Actor::Human => "human",
                            Actor::Agent => "agent",
                        };
                        broadcast_visual_project_delta(
                            state,
                            project_id,
                            actor_str,
                            &proj,
                            json!([{ "applied": eval.applied, "summary": eval.summary }]),
                        );
                    }
                    Some(
                        json!({
                            "type": "eval_result",
                            "req_id": req_id,
                            "ok": eval.compiled,
                            "eval": eval,
                            "shader_bundle": bundle,
                        })
                        .to_string(),
                    )
                }
                Ok(Err(e)) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
                Err(e) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
            }
        }
        ClientVisualWsMsg::Checkpoint { label, req_id } => {
            let st = state.clone();
            let pid = project_id.to_string();
            let res = tokio::task::spawn_blocking(move || {
                let meta = imaginarium_core::visual_checkpoint_create(&st.cfg, &pid, &label)?;
                let proj = imaginarium_core::visual_get_project(&st.cfg, &pid)?;
                Ok::<_, imaginarium_core::Error>((meta, proj))
            })
            .await;
            match res {
                Ok(Ok((meta, proj))) => {
                    broadcast_visual_project_delta(
                        state,
                        project_id,
                        "human",
                        &proj,
                        json!([{ "applied": true, "summary": format!("checkpoint {}", meta.label) }]),
                    );
                    Some(
                        json!({
                            "type": "ack",
                            "req_id": req_id,
                            "ok": true,
                            "checkpoint": meta,
                        })
                        .to_string(),
                    )
                }
                Ok(Err(e)) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
                Err(e) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
            }
        }
        ClientVisualWsMsg::Rollback {
            checkpoint_id,
            req_id,
        } => {
            let st = state.clone();
            let pid = project_id.to_string();
            let res = tokio::task::spawn_blocking(move || {
                imaginarium_core::visual_checkpoint_rollback(&st.cfg, &pid, &checkpoint_id)
            })
            .await;
            match res {
                Ok(Ok(proj)) => {
                    broadcast_visual_project_delta(
                        state,
                        project_id,
                        "human",
                        &proj,
                        json!([{ "applied": true, "summary": "rolled back checkpoint" }]),
                    );
                    Some(
                        json!({
                            "type": "ack",
                            "req_id": req_id,
                            "ok": true,
                            "project": proj,
                        })
                        .to_string(),
                    )
                }
                Ok(Err(e)) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
                Err(e) => Some(
                    json!({ "type": "error", "req_id": req_id, "error": e.to_string() })
                        .to_string(),
                ),
            }
        }
    }
}
