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
    }
}
