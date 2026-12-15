//! Native Stage & Pro VJ Texture Sharing Capability Descriptor (`OMT`, `Syphon`, `Spout2`,
//! Display-2 Borderless Stage, and Zero-Chrome LAN WebGPU/WebGL2 TV Stage URLs).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualIoCapabilities {
    pub platform: String,
    pub osc: ProtocolStatus,
    pub artnet: ProtocolStatus,
    pub sacn: ProtocolStatus,
    pub wled_ddp: ProtocolStatus,
    pub midi: ProtocolStatus,
    pub omt: ProtocolStatus,
    pub syphon: ProtocolStatus,
    pub spout2: ProtocolStatus,
    pub lan_tv_stage: ProtocolStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolStatus {
    pub available: bool,
    pub license: String,
    pub detail: String,
}

/// Report compiled & runtime Pro VJ I/O capabilities on this node.
pub fn io_capabilities() -> VisualIoCapabilities {
    let midi_devs = crate::midi::list_midi_devices();
    VisualIoCapabilities {
        platform: std::env::consts::OS.to_string(),
        osc: ProtocolStatus {
            available: true,
            license: "MIT/Apache-2.0 (rosc 0.11)".into(),
            detail: "Bidirectional UDP OSC send + /visual/param & /visual/cue command mapping"
                .into(),
        },
        artnet: ProtocolStatus {
            available: true,
            license: "MIT (artnet_protocol 0.4)".into(),
            detail: "DMX512 Art-Net 4 UDP:6454 (512 channels/universe, broadcast & unicast)".into(),
        },
        sacn: ProtocolStatus {
            available: true,
            license: "MIT/Apache-2.0 (sacn 0.12)".into(),
            detail: "ANSI E1.31 sACN UDP:5568 multi-universe lighting output".into(),
        },
        wled_ddp: ProtocolStatus {
            available: true,
            license: "MIT/Apache-2.0 (pure Rust)".into(),
            detail: "WLED Distributed Display Protocol UDP:4048 direct smart RGB LED strip sync"
                .into(),
        },
        midi: ProtocolStatus {
            available: cfg!(feature = "midi") || !midi_devs.inputs.is_empty(),
            license: "MIT (midir 0.11 / rawmidi)".into(),
            detail: format!(
                "{} input port(s), {} output port(s) detected (midir feature={})",
                midi_devs.inputs.len(),
                midi_devs.outputs.len(),
                midi_devs.midir_enabled
            ),
        },
        omt: ProtocolStatus {
            available: cfg!(feature = "omt"),
            license: "MIT (openmediatransport + vmx)".into(),
            detail: if cfg!(feature = "omt") {
                "Open Media Transport LAN video sharing active".into()
            } else {
                "Feature-gated (compile with `--features visual-io/omt` for LAN OMT video feed)"
                    .into()
            },
        },
        syphon: ProtocolStatus {
            available: cfg!(all(target_os = "macos", feature = "syphon")),
            license: "MIT (syphon-wgpu)".into(),
            detail: "macOS zero-copy Metal GPU texture sharing (enable `--features visual-io/syphon` on macOS)".into(),
        },
        spout2: ProtocolStatus {
            available: cfg!(all(target_os = "windows", feature = "spout")),
            license: "MIT/Apache-2.0 (spout)".into(),
            detail: "Windows zero-copy DX12 GPU texture sharing (enable `--features visual-io/spout` on Windows)".into(),
        },
        lan_tv_stage: ProtocolStatus {
            available: true,
            license: "MIT/Apache-2.0 (naga 30 WebGPU + WebGL2)".into(),
            detail: "Zero-chrome 60fps LAN TV Stage at /#/vj/stage/{project_id} (works on Pi-5, TVs, tablets)".into(),
        },
    }
}
