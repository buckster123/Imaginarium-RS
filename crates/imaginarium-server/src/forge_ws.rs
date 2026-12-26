//! Full-Duplex Multiplayer WebSocket Hub for Imaginarium Audio Forge (`GET /ws/audio/{id}`).
//!
//! Bidirectional JSON frames:
//! - Client -> Server:
//!   - `{ "type": "command", "actor": "human"|"agent", "commands": [...], "req_id"?: "..." }`
//!   - `{ "type": "audition", "track_id": "...", "phrase"?: "bass_riff_c2", "param_overrides"?: {}, "save_to_library"?: true, "req_id"?: "..." }`
//!   - `{ "type": "refresh" }`
//!   - `{ "type": "ping" }`
//! - Server -> Client:
//!   - `{ "type": "snapshot", "project_id", "project", "checkpoints", "events" }`
//!   - `{ "type": "state_delta", "project_id", "actor", "project", "outcomes", "events" }`
//!   - `{ "type": "telemetry", "project_id", "telemetry", "analysis"?, "render"? }`
//!   - `{ "type": "audition_result", "req_id"?, "audition" }`
//!   - `{ "type": "ack", "req_id"?, "ok": true, "outcomes", "project" }`
//!   - `{ "type": "error", "req_id"?, "error": "..." }`

use std::collections::BTreeMap;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use imaginarium_core::audio_core::{Actor, AudioCommand, AudioProject};
use imaginarium_core::jobs::JobStore;
use imaginarium_core::tokens::TokenScope;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::RequestAuth;
use crate::AppState;

/// Broadcast message forwarded to all WebSocket subscribers watching `project_id`.
#[derive(Debug, Clone)]
pub struct ForgeWsBroadcast {
    pub project_id: String,
    pub payload: String,
}

/// Broadcast a pre-serialized JSON frame to all subscribers watching `project_id`.
pub fn broadcast_forge_frame(state: &AppState, project_id: &str, frame: Value) {
    if state.forge_tx.receiver_count() == 0 {
        return;
    }
    if let Ok(payload) = serde_json::to_string(&frame) {
        let _ = state.forge_tx.send(ForgeWsBroadcast {
            project_id: project_id.to_string(),
            payload,
        });
    }
}

/// Broadcast a fresh full project snapshot (e.g., after HTTP/CLI/MCP command or rollback).
pub fn broadcast_forge_project_delta(
    state: &AppState,
    project_id: &str,
    actor: &str,
    project: &AudioProject,
    outcomes: Value,
) {
    if state.forge_tx.receiver_count() == 0 {
        return;
    }
    let store = match imaginarium_core::open_forge_store(&state.cfg) {
        Ok(s) => s,
        Err(_) => return,
    };
    let checkpoints = store.list_checkpoints(project_id).unwrap_or_default();
    let events = store
        .read_events(project_id, false, false)
        .unwrap_or_default();
    let tail_events: Vec<_> = events.into_iter().rev().take(40).collect();
    broadcast_forge_frame(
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
        }),
    );
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientWsMsg {
    Command {
        #[serde(default = "default_human_actor")]
        actor: Actor,
        commands: Vec<AudioCommand>,
        #[serde(default)]
        req_id: Option<String>,
    },
    Audition {
        track_id: String,
        #[serde(default)]
        phrase: Value,
        #[serde(default)]
        param_overrides: BTreeMap<String, f64>,
        #[serde(default = "default_true")]
        save_to_library: bool,
        #[serde(default)]
        req_id: Option<String>,
    },
    Refresh,
    Ping,
}

fn default_human_actor() -> Actor {
    Actor::Human
}

fn default_true() -> bool {
    true
}

/// WebSocket upgrade route: `GET /ws/audio/{id}` (`Read` for passive monitoring, `Write`/`Admin` for mutations).
pub async fn ws_audio_forge(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    auth: Option<axum::Extension<RequestAuth>>,
) -> Response {
    let scope = auth
        .map(|axum::Extension(a)| a.0.scope)
        .unwrap_or(TokenScope::Read);
    ws.on_upgrade(move |socket| handle_forge_socket(socket, state, project_id, scope))
}

fn build_snapshot_frame(state: &AppState, project_id: &str) -> Result<String, String> {
    let store = imaginarium_core::open_forge_store(&state.cfg).map_err(|e| e.to_string())?;
    let project = store.load_project(project_id).map_err(|e| e.to_string())?;
    let checkpoints = store.list_checkpoints(project_id).unwrap_or_default();
    let events = store
        .read_events(project_id, false, false)
        .unwrap_or_default();
    let tail_events: Vec<_> = events.into_iter().rev().take(40).collect();
    let val = json!({
        "type": "snapshot",
        "project_id": project_id,
        "project": project,
        "checkpoints": checkpoints,
        "events": tail_events,
    });
    serde_json::to_string(&val).map_err(|e| e.to_string())
}

async fn handle_forge_socket(
    socket: WebSocket,
    state: AppState,
    project_id: String,
    scope: TokenScope,
) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut bcast_rx = state.forge_tx.subscribe();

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
        Err(e) => {
            let msg = json!({ "type": "error", "error": e.to_string() }).to_string();
            let _ = ws_tx.send(Message::Text(msg.into())).await;
            return;
        }
    }

    loop {
        tokio::select! {
            bcast = bcast_rx.recv() => {
                match bcast {
                    Ok(ev) if ev.project_id == project_id => {
                        if ws_tx.send(Message::Text(ev.payload.into())).await.is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        // Resync cleanly if subscriber fell behind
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
                let Some(msg_res) = incoming else {
                    break;
                };
                let Ok(msg) = msg_res else {
                    break;
                };
                match msg {
                    Message::Text(txt) => {
                        let parsed: Result<ClientWsMsg, _> = serde_json::from_str(&txt);
                        match parsed {
                            Ok(ClientWsMsg::Ping) => {
                                if ws_tx.send(Message::Text(r#"{"type":"pong"}"#.into())).await.is_err() {
                                    break;
                                }
                            }
                            Ok(ClientWsMsg::Refresh) => {
                                let st = state.clone();
                                let pid = project_id.clone();
                                if let Ok(Ok(snap)) = tokio::task::spawn_blocking(move || build_snapshot_frame(&st, &pid)).await {
                                    if ws_tx.send(Message::Text(snap.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                            Ok(ClientWsMsg::Command { actor, commands, req_id }) => {
                                if !scope.allows(TokenScope::Write) {
                                    let err = json!({
                                        "type": "error",
                                        "req_id": req_id,
                                        "error": "insufficient token scope: write scope required for Audio Forge mutations",
                                    })
                                    .to_string();
                                    let _ = ws_tx.send(Message::Text(err.into())).await;
                                    continue;
                                }
                                if let Err(msg) = crate::routes::validate_remote_audio_commands(&state, &project_id, &commands, scope) {
                                    let err = json!({
                                        "type": "error",
                                        "req_id": req_id,
                                        "error": msg,
                                    })
                                    .to_string();
                                    let _ = ws_tx.send(Message::Text(err.into())).await;
                                    continue;
                                }
                                let st = state.clone();
                                let pid = project_id.clone();
                                let actor_label = match actor {
                                    Actor::Human => "human",
                                    Actor::Agent => "agent",
                                };
                                let res = tokio::task::spawn_blocking(move || {
                                    let store = imaginarium_core::open_forge_store(&st.cfg)
                                        .map_err(|e| e.to_string())?;
                                    store
                                        .apply_commands(&pid, actor, commands)
                                        .map_err(|e| e.to_string())
                                })
                                .await;
                                match res {
                                    Ok(Ok((project, outcomes))) => {
                                        let ack = json!({
                                            "type": "ack",
                                            "req_id": req_id,
                                            "ok": true,
                                            "outcomes": outcomes,
                                            "project": project,
                                        })
                                        .to_string();
                                        if ws_tx.send(Message::Text(ack.into())).await.is_err() {
                                            break;
                                        }
                                        broadcast_forge_project_delta(
                                            &state,
                                            &project_id,
                                            actor_label,
                                            &project,
                                            json!(outcomes),
                                        );
                                    }
                                    Ok(Err(e)) => {
                                        let err = json!({
                                            "type": "error",
                                            "req_id": req_id,
                                            "error": e,
                                        })
                                        .to_string();
                                        let _ = ws_tx.send(Message::Text(err.into())).await;
                                    }
                                    Err(e) => {
                                        let err = json!({
                                            "type": "error",
                                            "req_id": req_id,
                                            "error": e.to_string(),
                                        })
                                        .to_string();
                                        let _ = ws_tx.send(Message::Text(err.into())).await;
                                    }
                                }
                            }
                            Ok(ClientWsMsg::Audition {
                                track_id,
                                phrase,
                                param_overrides,
                                save_to_library,
                                req_id,
                            }) => {
                                if !scope.allows(TokenScope::Write) {
                                    let err = json!({
                                        "type": "error",
                                        "req_id": req_id,
                                        "error": "insufficient token scope: write scope required for audition",
                                    })
                                    .to_string();
                                    let _ = ws_tx.send(Message::Text(err.into())).await;
                                    continue;
                                }
                                let st = state.clone();
                                let pid = project_id.clone();
                                let res = tokio::task::spawn_blocking(move || -> Result<Value, String> {
                                    let jobs = JobStore::open(&st.cfg.db_path()).map_err(|e| e.to_string())?;
                                    let parsed_phrase = imaginarium_core::parse_audition_phrase_value(&phrase)
                                        .map_err(|e| e.to_string())?;
                                    let req = imaginarium_core::audio_analyze::AuditionRequest {
                                        phrase: parsed_phrase,
                                        param_overrides,
                                        seed: None,
                                        include_wav: save_to_library,
                                        include_spectrogram: false,
                                    };
                                    let aud = imaginarium_core::audition_track_to_library(
                                        &st.cfg,
                                        &pid,
                                        &track_id,
                                        &req,
                                        save_to_library,
                                        &st.library,
                                        &jobs,
                                    )
                                    .map_err(|e| e.to_string())?;
                                    Ok(json!(aud))
                                })
                                .await;
                                match res {
                                    Ok(Ok(aud)) => {
                                        let reply = json!({
                                            "type": "audition_result",
                                            "req_id": req_id,
                                            "ok": true,
                                            "audition": aud,
                                        })
                                        .to_string();
                                        if ws_tx.send(Message::Text(reply.into())).await.is_err() {
                                            break;
                                        }
                                    }
                                    Ok(Err(e)) => {
                                        let err = json!({
                                            "type": "error",
                                            "req_id": req_id,
                                            "error": e,
                                        })
                                        .to_string();
                                        let _ = ws_tx.send(Message::Text(err.into())).await;
                                    }
                                    Err(e) => {
                                        let err = json!({
                                            "type": "error",
                                            "req_id": req_id,
                                            "error": e.to_string(),
                                        })
                                        .to_string();
                                        let _ = ws_tx.send(Message::Text(err.into())).await;
                                    }
                                }
                            }
                            Err(e) => {
                                let err = json!({
                                    "type": "error",
                                    "error": format!("invalid ws frame: {e}"),
                                })
                                .to_string();
                                let _ = ws_tx.send(Message::Text(err.into())).await;
                            }
                        }
                    }
                    Message::Ping(p) => {
                        if ws_tx.send(Message::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
        }
    }
}
