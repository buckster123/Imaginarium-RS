//! MIDI Controller Discovery & CC -> `VisualCommand` Mapping Surface.
//!
//! Uses `midir 0.11` (MIT) when built with `--features midi`, and provides zero-C-dep
//! Linux ALSA rawmidi port discovery (`/dev/snd/midi*`) in default builds so CI &
//! headless nodes compile with zero native system header requirements!

use serde::{Deserialize, Serialize};
use visual_core::{VisualCommand, VisualValue};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiPortInfo {
    pub index: usize,
    pub name: String,
    pub direction: String,
    pub backend: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiDeviceReport {
    pub midir_enabled: bool,
    pub inputs: Vec<MidiPortInfo>,
    pub outputs: Vec<MidiPortInfo>,
}

/// Enumerate connected MIDI controller ports on this host.
pub fn list_midi_devices() -> MidiDeviceReport {
    #[cfg(feature = "midi")]
    {
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        if let Ok(mi) = midir::MidiInput::new("imaginarium-visual-io") {
            for (idx, p) in mi.ports().iter().enumerate() {
                if let Ok(name) = mi.port_name(p) {
                    inputs.push(MidiPortInfo {
                        index: idx,
                        name,
                        direction: "input".into(),
                        backend: "midir".into(),
                    });
                }
            }
        }
        if let Ok(mo) = midir::MidiOutput::new("imaginarium-visual-io") {
            for (idx, p) in mo.ports().iter().enumerate() {
                if let Ok(name) = mo.port_name(p) {
                    outputs.push(MidiPortInfo {
                        index: idx,
                        name,
                        direction: "output".into(),
                        backend: "midir".into(),
                    });
                }
            }
        }
        MidiDeviceReport {
            midir_enabled: true,
            inputs,
            outputs,
        }
    }

    #[cfg(not(feature = "midi"))]
    {
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        #[cfg(target_os = "linux")]
        if let Ok(rd) = std::fs::read_dir("/dev/snd") {
            let mut devs: Vec<String> = rd
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with("midi"))
                .collect();
            devs.sort();
            for (idx, dev) in devs.into_iter().enumerate() {
                inputs.push(MidiPortInfo {
                    index: idx,
                    name: format!("/dev/snd/{dev}"),
                    direction: "input".into(),
                    backend: "linux_rawmidi".into(),
                });
                outputs.push(MidiPortInfo {
                    index: idx,
                    name: format!("/dev/snd/{dev}"),
                    direction: "output".into(),
                    backend: "linux_rawmidi".into(),
                });
            }
        }
        MidiDeviceReport {
            midir_enabled: false,
            inputs,
            outputs,
        }
    }
}

/// Map a 7-bit MIDI CC value (`0..=127`) linearly into `[min, max]` and construct a
/// canonical `VisualCommand::SetParam`.
pub fn midi_cc_to_visual_command(
    layer_id: &str,
    param_name: &str,
    cc_value: u8,
    min: f32,
    max: f32,
) -> VisualCommand {
    let lo = if min.is_finite() { min } else { 0.0 };
    let hi = if max.is_finite() { max } else { 1.0 };
    let norm = (f32::from(cc_value.min(127)) / 127.0).clamp(0.0, 1.0);
    let mapped = lo + (hi - lo) * norm;
    let safe = if mapped.is_finite() {
        (mapped * 1000.0).round() / 1000.0
    } else {
        lo
    };
    VisualCommand::SetParam {
        path: format!("scene.layer.{layer_id}.uniform.{param_name}"),
        value: VisualValue::Float(safe),
    }
}
