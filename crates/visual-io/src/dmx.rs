//! Room Lighting & DMX512 Output:
//! - **Art-Net 4** (`artnet_protocol 0.4`, MIT, UDP port `6454`)
//! - **sACN / ANSI E1.31** (`sacn 0.12`, MIT/Apache-2.0, UDP port `5568`)
//! - **WLED DDP** (Distributed Display Protocol, 100% pure Rust, UDP port `4048` —
//!   drives ESP32/ESP8266 WLED smart RGB strips directly across the LAN!)

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, Context, Result};
use artnet_protocol::{ArtCommand, Output, PortAddress};
use sacn::source::SacnSource;
use serde::{Deserialize, Serialize};
use visual_core::{DmxFixture, VisualProject};

/// Supported lighting output protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightingProtocol {
    #[default]
    #[serde(rename = "artnet", alias = "art_net", alias = "art-net")]
    ArtNet,
    #[serde(alias = "e131")]
    Sacn,
    #[serde(alias = "wled", alias = "ddp")]
    WledDdp,
}

impl LightingProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ArtNet => "artnet",
            Self::Sacn => "sacn",
            Self::WledDdp => "wled_ddp",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "artnet" | "art-net" | "art_net" => Some(Self::ArtNet),
            "sacn" | "e131" | "e1.31" => Some(Self::Sacn),
            "wled" | "wled_ddp" | "ddp" => Some(Self::WledDdp),
            _ => None,
        }
    }
}

/// Request to transmit a DMX512 / WLED lighting frame over the local LAN.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LightingSendRequest {
    #[serde(default)]
    pub protocol: LightingProtocol,
    /// Destination `host:port` (defaults: Art-Net `:6454`, sACN `:5568`, WLED DDP `:4048`).
    pub target: String,
    /// DMX universe (1-based for sACN `1..=63999`, 0-based for Art-Net `0..=32767`).
    #[serde(default = "default_universe")]
    pub universe: u16,
    /// Optional explicit DMX channel values (`0..=255`, up to 512 channels).
    #[serde(default)]
    pub channels: Vec<u8>,
    /// Optional hex color (`#EEBA58`) expanded cleanly across `led_count` RGB pixels
    /// (for WLED DDP or RGB DMX fixtures when `channels` is empty).
    #[serde(default)]
    pub color_hex: Option<String>,
    /// Number of RGB pixels to fill when using `color_hex` (default `30` for WLED, `1` for DMX).
    #[serde(default)]
    pub led_count: Option<usize>,
    /// Master dimmer multiplier (`0.0..=1.0`, default `1.0`).
    #[serde(default = "default_brightness")]
    pub brightness: f32,
}

fn default_universe() -> u16 {
    1
}

fn default_brightness() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LightingSendResult {
    pub protocol: String,
    pub target: String,
    pub universe: u16,
    pub bytes_sent: usize,
    pub channels_written: usize,
}

pub fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(224);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(178);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(81);
        [r, g, b]
    } else {
        [224, 178, 81]
    }
}

fn build_rgb_payload(req: &LightingSendRequest) -> Vec<u8> {
    let dim = req.brightness.clamp(0.0, 1.0);
    if !req.channels.is_empty() {
        return req
            .channels
            .iter()
            .take(512)
            .map(|&v| (f32::from(v) * dim).round().clamp(0.0, 255.0) as u8)
            .collect();
    }
    let rgb = req
        .color_hex
        .as_deref()
        .map(parse_hex_rgb)
        .unwrap_or([224, 178, 81]);
    let default_leds = if req.protocol == LightingProtocol::WledDdp {
        30
    } else {
        1
    };
    let leds = req.led_count.unwrap_or(default_leds).clamp(1, 480);
    let mut out = Vec::with_capacity(leds * 3);
    for _ in 0..leds {
        out.push((f32::from(rgb[0]) * dim).round().clamp(0.0, 255.0) as u8);
        out.push((f32::from(rgb[1]) * dim).round().clamp(0.0, 255.0) as u8);
        out.push((f32::from(rgb[2]) * dim).round().clamp(0.0, 255.0) as u8);
    }
    out
}

/// Transmit an Art-Net 4 DMX512 `ArtOutput` packet over UDP (default port `6454`).
pub fn send_artnet_dmx(target: &str, universe: u16, channels: &[u8]) -> Result<LightingSendResult> {
    let dst = crate::resolve_lan_udp_target(target, Some(6454))?;
    let mut dmx = vec![0u8; channels.len().clamp(2, 512)];
    for (dst_b, &src) in dmx.iter_mut().zip(channels.iter()) {
        *dst_b = src;
    }
    let port_addr = PortAddress::try_from(universe.min(32767))
        .map_err(|e| anyhow!("invalid Art-Net universe {universe}: {e}"))?;
    let cmd = ArtCommand::Output(Output {
        data: dmx.clone().into(),
        port_address: port_addr,
        ..Output::default()
    });
    let packet = cmd
        .write_to_buffer()
        .map_err(|e| anyhow!("serialize Art-Net packet failed: {e}"))?;

    let bind_addr = if dst.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
    let sock = UdpSocket::bind(bind_addr).context("bind UDP socket for Art-Net")?;
    if matches!(dst.ip(), IpAddr::V4(v4) if v4.octets()[3] == 255) {
        let _ = sock.set_broadcast(true);
    }
    let bytes_sent = sock
        .send_to(&packet, dst)
        .with_context(|| format!("send Art-Net UDP packet to '{dst}'"))?;

    Ok(LightingSendResult {
        protocol: "artnet".into(),
        target: dst.to_string(),
        universe,
        bytes_sent,
        channels_written: dmx.len(),
    })
}

struct PersistentSacnSender {
    source: SacnSource,
    registered_universes: HashSet<u16>,
}

/// Transmit an ANSI E1.31 sACN universe packet over UDP (default port `5568`).
/// Reuses a persistent `SacnSource` so per-frame packets never trigger `Drop`-time
/// E1.31 `Stream_Terminated` teardown broadcasts!
pub fn send_sacn_dmx(target: &str, universe: u16, channels: &[u8]) -> Result<LightingSendResult> {
    static SACN_POOL: OnceLock<Mutex<Option<PersistentSacnSender>>> = OnceLock::new();
    let dst = crate::resolve_lan_udp_target(target, Some(5568))?;
    let univ = universe.clamp(1, 63999);
    let mut payload = Vec::with_capacity(1 + channels.len().min(512));
    payload.push(0u8); // ANSI E1.31 DMX start code 0x00
    payload.extend_from_slice(&channels[..channels.len().min(512)]);

    let mtx = SACN_POOL.get_or_init(|| Mutex::new(None));
    let mut guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let local_bind = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
        let source = SacnSource::with_ip("Imaginarium Visual Forge Mk2", local_bind)
            .map_err(|e| anyhow!("init sACN source: {e:?}"))?;
        *guard = Some(PersistentSacnSender {
            source,
            registered_universes: HashSet::new(),
        });
    }
    let sender = guard.as_mut().expect("initialized above");
    if !sender.registered_universes.contains(&univ) {
        sender
            .source
            .register_universe(univ)
            .map_err(|e| anyhow!("register sACN universe {univ}: {e:?}"))?;
        sender.registered_universes.insert(univ);
    }
    sender
        .source
        .send(&[univ], &payload, Some(100), Some(dst), None)
        .map_err(|e| anyhow!("send sACN E1.31 packet to '{dst}': {e:?}"))?;

    Ok(LightingSendResult {
        protocol: "sacn".into(),
        target: dst.to_string(),
        universe: univ,
        bytes_sent: payload.len(),
        channels_written: payload.len().saturating_sub(1),
    })
}

/// Transmit a WLED DDP (Distributed Display Protocol, UDP port `4048`) RGB LED frame.
///
/// 10-byte standard DDP header:
/// - Byte 0: `0x41` (version 1 + PUSH flag so WLED renders immediately!)
/// - Byte 1: rolling sequence (`1..=15` in low nibble per DDP spec)
/// - Byte 2: data type `0x01` (RGB 8-bit)
/// - Byte 3: output ID `0x01` (default WLED strip)
/// - Bytes 4..8: 32-bit big-endian byte offset (`0`)
/// - Bytes 8..10: 16-bit big-endian payload length (`N * 3` RGB triplet-aligned)
pub fn send_wled_ddp(target: &str, rgb_bytes: &[u8]) -> Result<LightingSendResult> {
    static DDP_SEQ: AtomicU8 = AtomicU8::new(0);
    let dst = crate::resolve_lan_udp_target(target, Some(4048))?;
    let aligned_rgb: Vec<u8> = if rgb_bytes.len() < 3 {
        let mut padded = vec![0u8; 3];
        padded[..rgb_bytes.len()].copy_from_slice(rgb_bytes);
        padded
    } else {
        let n = (rgb_bytes.len().min(1440) / 3) * 3;
        rgb_bytes[..n].to_vec()
    };
    let payload_len = aligned_rgb.len();
    let seq = (DDP_SEQ.fetch_add(1, Ordering::Relaxed) % 15) + 1;
    let mut pkt = Vec::with_capacity(10 + payload_len);
    pkt.push(0x41); // V1 | PUSH
    pkt.push(seq); // rolling sequence 1..=15
    pkt.push(0x01); // RGB 8-bit
    pkt.push(0x01); // default output device
    pkt.extend_from_slice(&0u32.to_be_bytes());
    pkt.extend_from_slice(&(payload_len as u16).to_be_bytes());
    pkt.extend_from_slice(&aligned_rgb);

    let bind_addr = if dst.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
    let sock = UdpSocket::bind(bind_addr).context("bind UDP socket for WLED DDP")?;
    let bytes_sent = sock
        .send_to(&pkt, dst)
        .with_context(|| format!("send WLED DDP packet to '{dst}'"))?;

    Ok(LightingSendResult {
        protocol: "wled_ddp".into(),
        target: dst.to_string(),
        universe: 0,
        bytes_sent,
        channels_written: payload_len,
    })
}

/// Unified lighting dispatch entrypoint (`artnet` | `sacn` | `wled_ddp`).
pub fn send_lighting_frame(req: &LightingSendRequest) -> Result<LightingSendResult> {
    let payload = build_rgb_payload(req);
    match req.protocol {
        LightingProtocol::ArtNet => send_artnet_dmx(&req.target, req.universe, &payload),
        LightingProtocol::Sacn => send_sacn_dmx(&req.target, req.universe, &payload),
        LightingProtocol::WledDdp => send_wled_ddp(&req.target, &payload),
    }
}

/// Sync all `DmxFixture`s configured on a `VisualProject` to a target LAN Art-Net/sACN
/// receiver using a live RGB palette color & brightness pulse!
pub fn sync_project_dmx_fixtures(
    project: &VisualProject,
    protocol: LightingProtocol,
    target: &str,
    color_hex: &str,
    brightness: f32,
) -> Result<Vec<LightingSendResult>> {
    let [r, g, b] = parse_hex_rgb(color_hex);
    let dim = brightness.clamp(0.0, 1.0);
    let sr = (f32::from(r) * dim).round().clamp(0.0, 255.0) as u8;
    let sg = (f32::from(g) * dim).round().clamp(0.0, 255.0) as u8;
    let sb = (f32::from(b) * dim).round().clamp(0.0, 255.0) as u8;

    if project.dmx_fixtures.is_empty() {
        let single = send_lighting_frame(&LightingSendRequest {
            protocol,
            target: target.to_string(),
            universe: 1,
            channels: Vec::new(),
            color_hex: Some(color_hex.to_string()),
            led_count: Some(if protocol == LightingProtocol::WledDdp {
                30
            } else {
                1
            }),
            brightness: dim,
        })?;
        return Ok(vec![single]);
    }

    // Group fixtures by universe and assemble packed 512-byte DMX frames!
    let mut universes: std::collections::BTreeMap<u16, Vec<u8>> = std::collections::BTreeMap::new();
    for fx in &project.dmx_fixtures {
        let buf = universes
            .entry(fx.universe)
            .or_insert_with(|| vec![0u8; 512]);
        write_fixture_rgb(buf, fx, sr, sg, sb);
    }

    let mut results = Vec::new();
    for (univ, buf) in universes {
        let res = match protocol {
            LightingProtocol::ArtNet => send_artnet_dmx(target, univ, &buf)?,
            LightingProtocol::Sacn => send_sacn_dmx(target, univ.max(1), &buf)?,
            LightingProtocol::WledDdp => send_wled_ddp(target, &buf)?,
        };
        results.push(res);
    }
    Ok(results)
}

fn write_fixture_rgb(buf: &mut [u8], fx: &DmxFixture, r: u8, g: u8, b: u8) {
    if fx.start_channel == 0 {
        return;
    }
    let base = (fx.start_channel - 1) as usize;
    if base >= buf.len() {
        return;
    }
    let ch = fx.channel_count.max(3) as usize;
    let w = r.min(g).min(b);
    for (offset, val) in [(0usize, r), (1, g), (2, b), (3, w)] {
        if offset < ch && base + offset < buf.len() {
            buf[base + offset] = val;
        }
    }
}
