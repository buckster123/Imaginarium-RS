//! Imaginarium Visual Forge Mk2 (Phase V5) — Pro VJ I/O & Room Lighting (`crates/visual-io`).
//!
//! 100% commercially permissive (MIT / Apache-2.0):
//! - Bidirectional **OSC** (`rosc 0.11`)
//! - **DMX512 Art-Net 4** (`artnet_protocol 0.4`, UDP:6454)
//! - **DMX512 sACN / E1.31** (`sacn 0.12`, UDP:5568)
//! - **WLED DDP** smart LED strips (pure Rust, UDP:4048)
//! - **MIDI** controller port enumeration & CC mapping (`midir 0.11` feature-gated + Linux rawmidi)
//! - **Stage & Texture Sharing** capability surface (`OMT`, `Syphon`, `Spout2`, LAN TV Stage)

pub mod dmx;
pub mod midi;
pub mod osc;
pub mod stage;

pub use dmx::{
    parse_hex_rgb, send_artnet_dmx, send_lighting_frame, send_sacn_dmx, send_wled_ddp,
    sync_project_dmx_fixtures, LightingProtocol, LightingSendRequest, LightingSendResult,
};
pub use midi::{list_midi_devices, midi_cc_to_visual_command, MidiDeviceReport, MidiPortInfo};
pub use osc::{
    osc_message_to_visual_command, recv_osc_once, send_osc_message, OscArgValue, OscSendRequest,
    OscSendResult,
};
pub use stage::{io_capabilities, ProtocolStatus, VisualIoCapabilities};

/// Validate and parse a local/LAN UDP target (`ip:port`, `[ipv6]:port`, `localhost:port`, or bare `ip`
/// when `default_port` is provided) without blocking DNS lookups or allowing public WAN UDP SSRF.
///
/// Permitted destinations by default:
/// - Loopback (`127.0.0.0/8`, `::1`, `localhost`)
/// - Private RFC1918 LAN (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`) & IPv6 ULA (`fc00::/7`)
/// - ANSI E1.31 sACN multicast (`239.255.0.0/16`) & Art-Net local broadcast (`255.255.255.255`)
///
/// Public WAN addresses, cloud metadata (`169.254.0.0/16`), unspecified (`0.0.0.0`), and arbitrary
/// DNS hostnames are rejected unless `IMAGINARIUM_ALLOW_WAN_UDP=1` is explicitly set.
pub fn resolve_lan_udp_target(
    target: &str,
    default_port: Option<u16>,
) -> anyhow::Result<std::net::SocketAddr> {
    use anyhow::bail;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    let raw = target.trim();
    if raw.is_empty() {
        bail!("UDP target cannot be empty");
    }

    let normalized = if let Some(rest) = raw.strip_prefix("localhost:") {
        format!("127.0.0.1:{rest}")
    } else if raw.eq_ignore_ascii_case("localhost") {
        match default_port {
            Some(p) => format!("127.0.0.1:{p}"),
            None => bail!("UDP target '{raw}' is missing ':port'"),
        }
    } else {
        raw.to_string()
    };

    let sock: SocketAddr = match normalized.parse::<SocketAddr>() {
        Ok(sa) => sa,
        Err(_) => {
            if let (Ok(ip), Some(port)) = (normalized.parse::<IpAddr>(), default_port) {
                SocketAddr::new(ip, port)
            } else {
                bail!(
                    "invalid UDP target '{raw}': expected literal LAN IP:port (DNS hostnames are rejected to prevent SSRF)"
                );
            }
        }
    };

    if sock.port() == 0 {
        bail!("UDP target '{raw}' must specify a non-zero port");
    }

    let allow_wan = std::env::var("IMAGINARIUM_ALLOW_WAN_UDP")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if allow_wan {
        return Ok(sock);
    }

    let allowed = match sock.ip() {
        IpAddr::V4(v4) => {
            if v4.is_unspecified() || v4.octets()[0] == 169 && v4.octets()[1] == 254 {
                false
            } else {
                let oct = v4.octets();
                let is_sacn_mcast = oct[0] == 239 && oct[1] == 255;
                v4.is_loopback() || v4.is_private() || v4 == Ipv4Addr::BROADCAST || is_sacn_mcast
            }
        }
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            v6.is_loopback() || is_ula
        }
    };

    if !allowed {
        bail!(
            "refusing UDP transmission to non-LAN address '{}' (only loopback, RFC1918 private LAN, sACN 239.255.0.0/16, or Art-Net broadcast are allowed)",
            sock
        );
    }

    Ok(sock)
}

#[cfg(test)]
mod tests {
    use std::net::UdpSocket;
    use std::time::Duration;

    use artnet_protocol::ArtCommand;
    use rosc::OscPacket;
    use visual_core::{DmxFixture, VisualCommand, VisualProject, VisualValue};

    use super::*;

    #[test]
    fn osc_udp_loopback_roundtrip_and_visual_command_mapping() {
        let rx = UdpSocket::bind("127.0.0.1:0").expect("bind loopback OSC rx");
        let addr = rx.local_addr().unwrap();

        let sent = send_osc_message(&OscSendRequest {
            target: addr.to_string(),
            address: "/visual/param/bg/glow_intensity".into(),
            args: vec![OscArgValue::Float(1.75)],
        })
        .expect("send OSC");
        assert!(sent.bytes_sent > 16);

        let pkt = recv_osc_once(&rx, Duration::from_secs(2)).expect("recv OSC");
        let OscPacket::Message(msg) = pkt else {
            panic!("expected OSC message");
        };
        assert_eq!(msg.addr, "/visual/param/bg/glow_intensity");
        let cmd = osc_message_to_visual_command(&msg).expect("translate OSC -> VisualCommand");
        assert_eq!(
            cmd,
            VisualCommand::SetParam {
                path: "scene.layer.bg.uniform.glow_intensity".into(),
                value: VisualValue::Float(1.75),
            }
        );
    }

    #[test]
    fn artnet_sacn_and_wled_ddp_loopback_packets_verify_cleanly() {
        // 1. Art-Net 4 loopback packet decode
        let rx_art = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx_art
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let res_art = send_artnet_dmx(
            &rx_art.local_addr().unwrap().to_string(),
            2,
            &[255, 180, 60],
        )
        .expect("send Art-Net");
        assert_eq!(res_art.channels_written, 3);
        let mut buf = [0u8; 1024];
        let (n, _) = rx_art.recv_from(&mut buf).expect("recv Art-Net");
        let decoded = ArtCommand::from_buffer(&buf[..n]).expect("decode Art-Net");
        match decoded {
            ArtCommand::Output(out) => {
                assert_eq!(u16::from(out.port_address), 2);
                assert_eq!(&out.data.as_ref()[..3], &[255, 180, 60]);
            }
            other => panic!("unexpected ArtCommand: {other:?}"),
        }

        // 2. sACN E1.31 loopback packet receipt
        let rx_sacn = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx_sacn
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let res_sacn = send_sacn_dmx(
            &rx_sacn.local_addr().unwrap().to_string(),
            1,
            &[200, 120, 40],
        )
        .expect("send sACN");
        assert_eq!(res_sacn.channels_written, 3);
        let (ns, _) = rx_sacn.recv_from(&mut buf).expect("recv sACN");
        assert!(
            ns > 100,
            "expected valid ANSI E1.31 ACN packet, got {ns} bytes"
        );

        // 3. WLED DDP loopback header + RGB payload verification
        let rx_ddp = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx_ddp
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut proj = VisualProject::new("WLED Room", (1920, 1080), 60, 1);
        proj.dmx_fixtures.push(DmxFixture {
            id: "desk_strip".into(),
            universe: 1,
            start_channel: 1,
            channel_count: 3,
            channels: Vec::new(),
        });
        let synced = sync_project_dmx_fixtures(
            &proj,
            LightingProtocol::WledDdp,
            &rx_ddp.local_addr().unwrap().to_string(),
            "#EEBA58",
            1.0,
        )
        .expect("sync WLED DDP");
        assert_eq!(synced.len(), 1);
        let (nd, _) = rx_ddp.recv_from(&mut buf).expect("recv WLED DDP");
        assert!(nd >= 13);
        assert_eq!(buf[0], 0x41); // DDP v1 + PUSH
        assert_eq!(&buf[10..13], &[0xEE, 0xBA, 0x58]); // exact brushed gold RGB!
    }

    #[test]
    fn midi_cc_mapping_and_capabilities_report() {
        let cmd = midi_cc_to_visual_command("bg", "speed", 127, 0.2, 3.0);
        assert_eq!(
            cmd,
            VisualCommand::SetParam {
                path: "scene.layer.bg.uniform.speed".into(),
                value: VisualValue::Float(3.0),
            }
        );
        let caps = io_capabilities();
        assert!(caps.osc.available);
        assert!(caps.artnet.available);
        assert!(caps.sacn.available);
        assert!(caps.wled_ddp.available);
        assert!(caps.lan_tv_stage.available);
        assert!(!caps.omt.available);
    }

    #[test]
    fn udp_target_validator_blocks_wan_metadata_and_dns_while_allowing_lan_defaults() {
        assert!(resolve_lan_udp_target("8.8.8.8:9000", None).is_err());
        assert!(resolve_lan_udp_target("169.254.169.254:80", None).is_err());
        assert!(resolve_lan_udp_target("evil.example.com:9000", None).is_err());
        assert!(resolve_lan_udp_target("0.0.0.0:6454", None).is_err());

        assert_eq!(
            resolve_lan_udp_target("192.168.1.50", Some(4048))
                .unwrap()
                .port(),
            4048
        );
        assert_eq!(
            resolve_lan_udp_target("localhost:9000", None)
                .unwrap()
                .to_string(),
            "127.0.0.1:9000"
        );
        assert_eq!(
            resolve_lan_udp_target("239.255.0.1", Some(5568))
                .unwrap()
                .port(),
            5568
        );
    }
}
