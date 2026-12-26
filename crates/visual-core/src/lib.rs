//! Imaginarium Visual Forge (Mk2) Core — pure-Rust, zero-GPU-dependency visual project
//! state, full-duplex `VisualCommand` bus, `SignalBindingEvaluator`, ITU-R BT.1702
//! `PhotosensitivityGovernor`, WGSL `@param(...)` manifest extractor, and atomic checkpoint store.

pub mod command;
pub mod model;
pub mod safety;
pub mod store;
pub mod wgsl_params;

pub use audio_core::{Actor, LiveTelemetryFrame, LockMode, LookaheadCue};
pub use command::{apply_param_path, apply_visual_command, VisualCommand, VisualCommandOutcome};
pub use model::{
    sample_telemetry_signal, AnatomyVisualMode, BlendMode, CameraRig, DmxFixture, LayerSource,
    MacroCue, MappingCurve, SignalBinding, SignalBindingEvaluator, VectorNode, VisualDuplexEvent,
    VisualLayer, VisualManifest, VisualParamKind, VisualParamSpec, VisualProject, VisualValue,
};
pub use safety::{
    apply_post_compositor_gain_rgba, PhotosensitivityGovernor, PhotosensitivityPolicy,
    SafetyDecision,
};
pub use store::{VisualCheckpointMeta, VisualForgeStore};
pub use wgsl_params::extract_wgsl_manifest;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn wgsl_param_extractor_parses_annotations() {
        let src = r#"
// @param(fold_scale, 0.2, 4.0, 1.4, "Fold Scale")
// @param(glow_amt, 0.0, 3.0, 1.2)
// @param(fold_scale, 0.0, 1.0, 0.5) // duplicate ignored
fn fs_main() -> vec4<f32> { return vec4<f32>(0.0); }
"#;
        let m = extract_wgsl_manifest(src);
        assert_eq!(m.params.len(), 2);
        assert_eq!(m.params[0].name, "fold_scale");
        assert_eq!(m.params[0].label, "Fold Scale");
        assert!((m.params[0].default - 1.4).abs() < 1e-5);
        assert_eq!(m.params[1].name, "glow_amt");
        assert_eq!(m.params[1].label, "Glow Amt");
    }

    #[test]
    fn duplex_command_bus_enforces_locks_and_human_gestures() {
        let mut proj = VisualProject::new("Meridian VJ", (1920, 1080), 60, 42);
        let eval = apply_visual_command(
            &mut proj,
            Actor::Agent,
            &VisualCommand::EvalWgslShader {
                layer_id: "bg".into(),
                code: "// @param(warp, 0.0, 2.0, 0.8)\nfn fs_main() {}".into(),
                entry_point: "fs_main".into(),
                feedback_taps: 1,
            },
        );
        assert!(eval.applied);
        assert_eq!(proj.layers.len(), 1);
        assert_eq!(proj.layers[0].manifest.params.len(), 1);

        // Human locks warp with HardLock and tweaks opacity
        let lck = apply_visual_command(
            &mut proj,
            Actor::Human,
            &VisualCommand::ToggleLock {
                path: "scene.layer.bg.uniform.warp".into(),
                mode: LockMode::HardLock,
            },
        );
        assert!(lck.applied);

        // Agent mutation on HardLocked uniform must fail cleanly
        let rej = apply_visual_command(
            &mut proj,
            Actor::Agent,
            &VisualCommand::SetParam {
                path: "scene.layer.bg.uniform.warp".into(),
                value: VisualValue::Float(1.9),
            },
        );
        assert!(!rej.applied);
        assert!(rej
            .events
            .iter()
            .any(|e| matches!(e, VisualDuplexEvent::LockRejected { .. })));

        // Human gesture emits HumanGesture event
        let hum = apply_visual_command(
            &mut proj,
            Actor::Human,
            &VisualCommand::SetLayerBlend {
                layer_id: "bg".into(),
                opacity: Some(0.72),
                blend_mode: Some(BlendMode::Add),
                enabled: None,
            },
        );
        assert!(hum.applied);
        assert!(hum
            .events
            .iter()
            .any(|e| matches!(e, VisualDuplexEvent::HumanGesture { .. })));
    }

    #[test]
    fn photosensitivity_governor_clamps_unsafe_strobe() {
        let mut gov = PhotosensitivityGovernor::new(PhotosensitivityPolicy::default());
        let dt = 1.0 / 24.0; // 24 fps
        let mut clamped_seen = false;
        // Rapidly alternate black (0.05) and white (0.95) -> 12 Hz strobe!
        for i in 0..24 {
            let luma = if i % 2 == 0 { 0.05 } else { 0.95 };
            let dec = gov.step(luma, 0.0, dt);
            if dec.clamped {
                clamped_seen = true;
                assert!(dec.exposure_gain < 1.0);
            }
        }
        assert!(
            clamped_seen,
            "12 Hz strobe must trigger ITU-R BT.1702 clamp"
        );
        assert!(gov.total_clamps > 0);

        // Multi-frame 4 Hz sine/triangle ramp at 120 fps (0.05 <-> 0.95 over 15 frames = 0.06/frame)
        // previously evaded t vs t-1 delta checks; turning-point extrema must catch it!
        let mut ramp_gov = PhotosensitivityGovernor::new(PhotosensitivityPolicy::default());
        let dt_120 = 1.0 / 120.0;
        let mut ramp_clamped = false;
        for f in 0..120 {
            let phase = (f as f32 / 120.0) * 4.0 * std::f32::consts::TAU;
            let luma = 0.50 + 0.45 * phase.sin();
            let dec = ramp_gov.step(luma, 0.0, dt_120);
            if dec.clamped {
                ramp_clamped = true;
            }
        }
        assert!(
            ramp_clamped,
            "4 Hz 120fps multi-frame sine strobe must trigger turning-point BT.1702 clamp"
        );

        // NaN input must be sanitized and never blind subsequent checks.
        let _ = ramp_gov.step(f32::NAN, f32::NAN, dt_120);
        assert!(ramp_gov.step(0.5, 0.0, dt_120).exposure_gain.is_finite());
    }

    #[test]
    fn signal_binding_evaluator_reads_bands_probes_and_lookahead() {
        let mut proj = VisualProject::new("Chrono Test", (1920, 1080), 60, 7);
        proj.bindings.push(SignalBinding {
            id: "b1".into(),
            source_signal: "audio.band.sub".into(),
            target_path: "scene.layer.bg.uniform.sub_push".into(),
            curve: MappingCurve::Linear,
            range: (0.0, 2.0),
            enabled: true,
        });
        proj.bindings.push(SignalBinding {
            id: "b2".into(),
            source_signal: "lookahead.drop_urgency".into(),
            target_path: "scene.layer.bg.uniform.pre_drop".into(),
            curve: MappingCurve::Linear,
            range: (0.0, 1.0),
            enabled: true,
        });
        proj.bindings.push(SignalBinding {
            id: "b3".into(),
            source_signal: "audio.probe.eigen_bell.mesh_grid_8x8".into(),
            target_path: "scene.layer.bg.uniform.wave_rms".into(),
            curve: MappingCurve::Linear,
            range: (0.0, 1.0),
            enabled: true,
        });

        let mut probes = BTreeMap::new();
        probes.insert("eigen_bell.mesh_grid_8x8".to_string(), vec![0.5; 64]);

        let frame = LiveTelemetryFrame {
            project_id: "p1".into(),
            beat_pos: 30.0,
            bpm: 108.0,
            master_peak_db: [-6.0, -6.0],
            master_bands_7: [0.8, 0.6, 0.3, 0.2, 0.1, 0.1, 0.05],
            track_envelopes: BTreeMap::new(),
            synth_probes: probes,
            lookahead: Some(LookaheadCue {
                beats_to_next_section: 2.0,
                next_section_energy_delta: 0.6,
                upcoming_onsets_ms: vec![40.0],
            }),
        };

        let mut eval = SignalBindingEvaluator::default();
        let vals = eval.evaluate(&proj, &frame, 16.67);
        assert!((vals["scene.layer.bg.uniform.sub_push"] - 1.6).abs() < 1e-4);
        assert!(vals["scene.layer.bg.uniform.pre_drop"] > 0.5);
        assert!((vals["scene.layer.bg.uniform.wave_rms"] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn store_checkpoint_rollback_and_events_roundtrip() {
        let dir = std::env::temp_dir().join(format!("visual-core-test-{}", ulid::Ulid::new()));
        let store = VisualForgeStore::open(&dir).unwrap();
        let mut proj = VisualProject::new("Stage 1", (1280, 720), 60, 1);
        store.save_project(&proj).unwrap();

        let chk = store.create_checkpoint(&proj, "initial").unwrap();
        proj.name = "Mutated".into();
        store.save_project(&proj).unwrap();

        let restored = store
            .rollback_checkpoint(&proj.id, &chk.checkpoint_id)
            .unwrap();
        assert_eq!(restored.name, "Stage 1");

        let evs = store.read_events(&proj.id, true, true).unwrap();
        assert_eq!(evs.len(), 1);
        let evs2 = store.read_events(&proj.id, true, true).unwrap();
        assert!(evs2.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
