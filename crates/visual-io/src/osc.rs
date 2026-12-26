//! Bidirectional Open Sound Control (OSC 1.0/1.1) via `rosc 0.11` (MIT/Apache-2.0).
//!
//! Supports:
//! - Sending typed OSC messages (`float`, `int`, `bool`, `string`) to any UDP target
//!   (Resolume, TouchDesigner, VDMX, Max/MSP, Chataigne, Ableton OSC bridges).
//! - Decoding incoming OSC packets into canonical `VisualCommand`s:
//!   - `/visual/param/<layer_id>/<param_name>` + float/bool -> `VisualCommand::SetParam`
//!   - `/visual/cue/<cue_name>` -> `VisualCommand::TriggerMacroCue`
//!   - `/visual/opacity/<layer_id>` + float -> `VisualCommand::SetLayerBlend`

use std::net::UdpSocket;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use rosc::{encoder, OscMessage, OscPacket, OscType};
use serde::{Deserialize, Serialize};
use visual_core::{VisualCommand, VisualValue};

/// Typed JSON-friendly OSC argument for MCP / HTTP / CLI dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OscArgValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    Text(String),
}

impl OscArgValue {
    pub fn to_osc_type(&self) -> OscType {
        match self {
            Self::Bool(b) => OscType::Bool(*b),
            Self::Int(i) => OscType::Int(*i),
            Self::Float(f) => OscType::Float(*f),
            Self::Text(s) => OscType::String(s.clone()),
        }
    }
}

/// Request to send an OSC message over UDP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OscSendRequest {
    /// Destination `host:port` (e.g. `"127.0.0.1:9000"` or `"192.168.0.50:7000"`).
    pub target: String,
    /// OSC address pattern (e.g. `"/visual/param/bg/glow_intensity"`).
    pub address: String,
    #[serde(default)]
    pub args: Vec<OscArgValue>,
}

/// Result returned after sending an OSC UDP packet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OscSendResult {
    pub target: String,
    pub address: String,
    pub bytes_sent: usize,
    pub arg_count: usize,
}

/// Encode and transmit a single OSC message over UDP.
pub fn send_osc_message(req: &OscSendRequest) -> Result<OscSendResult> {
    if !req.address.starts_with('/') {
        return Err(anyhow!(
            "OSC address must start with '/' (got {:?})",
            req.address
        ));
    }
    let dst = crate::resolve_lan_udp_target(&req.target, None)?;
    let msg = OscMessage {
        addr: req.address.clone(),
        args: req.args.iter().map(OscArgValue::to_osc_type).collect(),
    };
    let buf = encoder::encode(&OscPacket::Message(msg))
        .map_err(|e| anyhow!("encode OSC packet failed: {e:?}"))?;

    let bind_addr = if dst.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
    let sock = UdpSocket::bind(bind_addr).context("bind ephemeral UDP socket for OSC send")?;
    let bytes_sent = sock
        .send_to(&buf, dst)
        .with_context(|| format!("send OSC UDP packet to '{dst}'"))?;

    Ok(OscSendResult {
        target: dst.to_string(),
        address: req.address.clone(),
        bytes_sent,
        arg_count: req.args.len(),
    })
}

/// Translate an incoming `OscMessage` into a Visual Forge `VisualCommand` when it matches
/// our canonical VJ address map (`/visual/param/{layer}/{name}`, `/visual/cue/{name}`,
/// `/visual/opacity/{layer}`).
pub fn osc_message_to_visual_command(msg: &OscMessage) -> Option<VisualCommand> {
    let parts: Vec<&str> = msg
        .addr
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    if parts.len() == 4 && parts[0] == "visual" && parts[1] == "param" {
        let layer_id = parts[2];
        let param_name = parts[3];
        let val = match msg.args.first()? {
            OscType::Float(f) if f.is_finite() => VisualValue::Float(*f),
            OscType::Double(d) if d.is_finite() => {
                let f = *d as f32;
                if !f.is_finite() {
                    return None;
                }
                VisualValue::Float(f)
            }
            OscType::Int(i) => VisualValue::Float(*i as f32),
            OscType::Bool(b) => VisualValue::Bool(*b),
            OscType::String(s) => VisualValue::Text(s.clone()),
            _ => return None,
        };
        return Some(VisualCommand::SetParam {
            path: format!("scene.layer.{layer_id}.uniform.{param_name}"),
            value: val,
        });
    }

    if parts.len() == 3 && parts[0] == "visual" && parts[1] == "cue" {
        return Some(VisualCommand::TriggerMacroCue {
            cue_name: parts[2].to_string(),
        });
    }

    if parts.len() == 3 && parts[0] == "visual" && parts[1] == "opacity" {
        let opacity = match msg.args.first()? {
            OscType::Float(f) if f.is_finite() => *f,
            OscType::Double(d) if d.is_finite() => {
                let f = *d as f32;
                if !f.is_finite() {
                    return None;
                }
                f
            }
            OscType::Int(i) => (*i as f32) / 127.0,
            _ => return None,
        };
        return Some(VisualCommand::SetLayerBlend {
            layer_id: parts[2].to_string(),
            opacity: Some(opacity.clamp(0.0, 1.0)),
            blend_mode: None,
            enabled: None,
        });
    }

    None
}

/// Poll a bound UDP socket for one incoming OSC packet within `timeout` (used for tests &
/// single-shot OSC probe/capture).
pub fn recv_osc_once(sock: &UdpSocket, timeout: Duration) -> Result<OscPacket> {
    sock.set_read_timeout(Some(timeout))?;
    let mut buf = [0u8; 4096];
    let (n, _) = sock.recv_from(&mut buf)?;
    let (_, pkt) = rosc::decoder::decode_udp(&buf[..n])
        .map_err(|e| anyhow!("decode incoming OSC UDP packet: {e:?}"))?;
    Ok(pkt)
}
