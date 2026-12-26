//! Imaginarium Audio Forge — Core Engine & Full-Duplex Spine (Phase 1).

pub mod command;
pub mod engine;
pub mod midi;
pub mod rng;
pub mod sampler;
pub mod store;
pub mod synth;
pub mod telemetry;
pub mod tuning;
pub mod types;

pub use command::{apply_command, AudioCommand, CommandOutcome};
pub use engine::{
    beat_to_seconds, build_track_synth, encode_wav_24bit, render_project,
    render_project_with_buffers, RenderBuffers, RenderOptions, RenderOutput,
};
pub use midi::{export_pattern_to_midi_bytes, import_midi_bytes};
pub use rng::{derive_event_seed, SeededRng};
pub use sampler::{load_wav_48k, BasicSynth, LoadedSample, SamplerSynth};
pub use store::{AudioForgeStore, ProjectSummary};
pub use synth::{
    plugin_factory, register_plugin_factory, AudioPluginFactory, ControlSpec, ControlValue,
    InstrumentManifest, MacroSpec, ProbeSpec, TrackFx, UniversalSynth,
};
pub use telemetry::{LiveTelemetryFrame, LookaheadCue};
pub use tuning::{
    hz_to_midi, midi_to_hz, solve_ratio_gravity_chord, RatioGravityConfig, SolvedVoicePitch,
    TuningSolution,
};
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> (AudioForgeStore, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("audio-core-test-{tag}-{}", ulid::Ulid::new()));
        let store = AudioForgeStore::open(&dir).unwrap();
        (store, dir)
    }

    #[test]
    fn lock_mode_enforces_hard_lock_soft_guard_and_emits_human_duplex_events() {
        let (store, root) = temp_store("locks");
        let proj = store
            .create_project("Lock Test", 128.0, None, Some(42))
            .unwrap();

        // Create a track
        store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![AudioCommand::CreateTrack {
                    track_id: "bass".into(),
                    name: "Sub Bass".into(),
                    source: SoundSource::BasicSynth {
                        waveform: BasicSynthWaveform::SubSine,
                        adsr: Adsr::default(),
                        cutoff: 0.7,
                        params: Default::default(),
                    },
                    bus_id: None,
                }],
            )
            .unwrap();

        // Human nudges cutoff and flips HardLock on `track.bass.inst.cutoff`
        let (_, human_out) = store
            .apply_commands(
                &proj.id,
                Actor::Human,
                vec![
                    AudioCommand::SetParam {
                        target: "track.bass.inst.cutoff".into(),
                        value: 0.42,
                    },
                    AudioCommand::SetLock {
                        path: "track.bass.inst.cutoff".into(),
                        mode: LockMode::HardLock,
                    },
                    AudioCommand::SetLock {
                        path: "track.bass.gain_db".into(),
                        mode: LockMode::SoftGuard,
                    },
                ],
            )
            .unwrap();
        assert!(human_out.iter().all(|o| o.applied));

        // Agent tries to overwrite HardLocked cutoff -> rejected! SoftGuard gain -> allowed with warning!
        let (updated, agent_out) = store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![
                    AudioCommand::SetParam {
                        target: "track.bass.inst.cutoff".into(),
                        value: 0.99,
                    },
                    AudioCommand::SetParam {
                        target: "track.bass.gain_db".into(),
                        value: -3.5,
                    },
                ],
            )
            .unwrap();
        assert!(!agent_out[0].applied);
        assert!(agent_out[1].applied);
        assert!(!agent_out[1].warnings.is_empty());

        // Cutoff remained at human's 0.42; gain updated to -3.5
        if let SoundSource::BasicSynth { cutoff, .. } = updated.tracks["bass"].source {
            assert!((cutoff - 0.42).abs() < 1e-5);
        } else {
            panic!("expected BasicSynth");
        }
        assert!((updated.tracks["bass"].gain_db - (-3.5)).abs() < 1e-5);

        let events = store.read_events(&proj.id, true, true).unwrap();
        assert!(events
            .iter()
            .any(|e| matches!(e, DuplexEvent::HumanGesture { .. })));
        assert!(events
            .iter()
            .any(|e| matches!(e, DuplexEvent::LockRejected { .. })));
        assert!(events
            .iter()
            .any(|e| matches!(e, DuplexEvent::SoftGuardCrossed { .. })));
        // Drained inbox is now empty
        assert!(store.read_events(&proj.id, true, false).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn offline_render_is_bit_identical_supports_stems_wav_sampler_and_checkpoint_rollback() {
        let (store, root) = temp_store("e2e-render");
        let proj = store
            .create_project(
                "DJ MC 4-Bar Beat",
                128.0,
                Some("F# minor".into()),
                Some(777),
            )
            .unwrap();
        let proj_dir = store.project_dir(&proj.id).unwrap();

        // Synthesize a real 44.1 kHz WAV percussion hit to exercise cubic resampling + Sampler
        let hit_path = proj_dir.join("samples").join("clap_44k.wav");
        let mut hit_l = Vec::with_capacity(4410);
        let mut hit_r = Vec::with_capacity(4410);
        let mut rng = SeededRng::new(99);
        for i in 0..4410 {
            let env = (-(i as f32) / 900.0).exp();
            hit_l.push(rng.next_bipolar() * env * 0.7);
            hit_r.push(rng.next_bipolar() * env * 0.7);
        }
        std::fs::write(&hit_path, encode_wav_24bit(&hit_l, &hit_r, 44_100).unwrap()).unwrap();

        store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![
                    AudioCommand::RegisterSample {
                        asset: SampleAsset {
                            id: "clap".into(),
                            file_path: "samples/clap_44k.wav".into(),
                            raw_file_path: None,
                            library_ref: None,
                            sample_rate: 44_100,
                            channels: 2,
                            duration_s: 0.1,
                            root_note: 60,
                            detected_pitch_hz: None,
                            estimated_bpm: None,
                            loop_start_frame: None,
                            loop_end_frame: None,
                            recipe: Vec::new(),
                            note: Some("synthetic 44.1k clap".into()),
                        },
                    },
                    AudioCommand::CreateTrack {
                        track_id: "kick".into(),
                        name: "Kick".into(),
                        source: SoundSource::BasicSynth {
                            waveform: BasicSynthWaveform::KickDrum,
                            adsr: Adsr::default(),
                            cutoff: 0.9,
                            params: Default::default(),
                        },
                        bus_id: None,
                    },
                    AudioCommand::CreateTrack {
                        track_id: "clap".into(),
                        name: "Clap Sampler".into(),
                        source: SoundSource::Sampler {
                            sample_id: "clap".into(),
                            root_note: 60,
                            mode: SamplerMode::OneShot,
                            adsr: Adsr::default(),
                        },
                        bus_id: None,
                    },
                    AudioCommand::CreateTrack {
                        track_id: "hat".into(),
                        name: "Closed Hat".into(),
                        source: SoundSource::BasicSynth {
                            waveform: BasicSynthWaveform::ClosedHat,
                            adsr: Adsr::default(),
                            cutoff: 0.95,
                            params: Default::default(),
                        },
                        bus_id: None,
                    },
                    AudioCommand::UpsertPattern {
                        pattern: Pattern {
                            id: "p_kick".into(),
                            length_beats: 4.0,
                            steps_per_beat: 4,
                            events: (0..4)
                                .map(|b| NoteEvent {
                                    beat: f64::from(b),
                                    duration_beats: 0.5,
                                    note: 36,
                                    velocity: 0.95,
                                    probability: 1.0,
                                    ratchet: 1,
                                    expression: None,
                                })
                                .collect(),
                            automation: Default::default(),
                        },
                    },
                    AudioCommand::UpsertPattern {
                        pattern: Pattern {
                            id: "p_clap".into(),
                            length_beats: 4.0,
                            steps_per_beat: 4,
                            events: vec![
                                NoteEvent {
                                    beat: 1.0,
                                    duration_beats: 0.5,
                                    note: 60,
                                    velocity: 0.88,
                                    probability: 1.0,
                                    ratchet: 1,
                                    expression: None,
                                },
                                NoteEvent {
                                    beat: 3.0,
                                    duration_beats: 0.5,
                                    note: 62,
                                    velocity: 0.85,
                                    probability: 0.75,
                                    ratchet: 2,
                                    expression: None,
                                },
                            ],
                            automation: Default::default(),
                        },
                    },
                    AudioCommand::PlaceClip {
                        track_id: "kick".into(),
                        pattern_id: "p_kick".into(),
                        start_beat: 0.0,
                        repeats: 4,
                    },
                    AudioCommand::PlaceClip {
                        track_id: "clap".into(),
                        pattern_id: "p_clap".into(),
                        start_beat: 0.0,
                        repeats: 4,
                    },
                ],
            )
            .unwrap();

        let chk = store.create_checkpoint(&proj.id, "v1_groove").unwrap();
        let loaded = store.load_project(&proj.id).unwrap();
        let opts = RenderOptions {
            start_beat: 0.0,
            end_beat: 16.0,
            render_stems: true,
        };
        let r1 = render_project(&loaded, &opts, &proj_dir).unwrap();
        let r2 = render_project(&loaded, &opts, &proj_dir).unwrap();

        // Bit-identical across renders even with probability=0.75 & noise sampler!
        assert_eq!(r1.sha256, r2.sha256);
        assert_eq!(r1.master_wav, r2.master_wav);
        assert_eq!(r1.sample_rate, 48_000);
        // 16 beats @ 128 BPM = 7.500 seconds = 360_000 frames
        assert_eq!(r1.total_frames, 360_000);
        assert!(r1.stems_wav.contains_key("kick"));
        assert!(r1.stems_wav.contains_key("clap"));
        assert!(r1.telemetry.master_peak_db[0] > -24.0);
        assert!(r1.telemetry.master_peak_db[0] <= 0.0);

        // Modify pattern, verify different hash, then rollback and verify exact original hash!
        store
            .apply_commands(
                &proj.id,
                Actor::Agent,
                vec![AudioCommand::PatchPatternEvents {
                    pattern_id: "p_kick".into(),
                    remove_range: Some((2.0, 4.0)),
                    add: vec![],
                }],
            )
            .unwrap();
        let modified = store.load_project(&proj.id).unwrap();
        let r_mod = render_project(&modified, &opts, &proj_dir).unwrap();
        assert_ne!(r_mod.sha256, r1.sha256);

        let restored = store
            .rollback_checkpoint(&proj.id, &chk.checkpoint_id)
            .unwrap();
        let r_restored = render_project(&restored, &opts, &proj_dir).unwrap();
        assert_eq!(r_restored.sha256, r1.sha256);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn midi_export_and_import_round_trips_notes_and_tempo() {
        let pat = Pattern {
            id: "melody".into(),
            length_beats: 4.0,
            steps_per_beat: 4,
            events: vec![
                NoteEvent {
                    beat: 0.0,
                    duration_beats: 1.0,
                    note: 54,
                    velocity: 0.9,
                    probability: 1.0,
                    ratchet: 1,
                    expression: None,
                },
                NoteEvent {
                    beat: 1.5,
                    duration_beats: 0.5,
                    note: 57,
                    velocity: 0.75,
                    probability: 1.0,
                    ratchet: 1,
                    expression: None,
                },
                NoteEvent {
                    beat: 2.0,
                    duration_beats: 2.0,
                    note: 61,
                    velocity: 0.85,
                    probability: 1.0,
                    ratchet: 1,
                    expression: None,
                },
            ],
            automation: Default::default(),
        };
        let bytes = export_pattern_to_midi_bytes(&pat, 130.0).unwrap();
        let (re, bpm) = import_midi_bytes(&bytes, "reimported").unwrap();
        assert!((bpm.unwrap() - 130.0).abs() < 0.2);
        assert_eq!(re.events.len(), 3);
        assert_eq!(re.events[0].note, 54);
        assert_eq!(re.events[1].note, 57);
        assert!((re.events[1].beat - 1.5).abs() < 0.01);
        assert_eq!(re.events[2].note, 61);
        assert!((re.events[2].duration_beats - 2.0).abs() < 0.02);
    }

    #[test]
    fn descendant_hard_lock_blocks_container_replace_and_preserves_fx_on_remount() {
        let mut proj = AudioProject::new("p1", "Lock & Remount", 120.0, 42);
        apply_command(
            &mut proj,
            Actor::Human,
            AudioCommand::CreateTrack {
                track_id: "lead".into(),
                name: "Lead".into(),
                source: SoundSource::BasicSynth {
                    waveform: BasicSynthWaveform::WarmSaw,
                    adsr: Adsr::default(),
                    cutoff: 0.5,
                    params: Default::default(),
                },
                bus_id: None,
            },
        )
        .unwrap();
        apply_command(
            &mut proj,
            Actor::Human,
            AudioCommand::SetMixer {
                track_id: "lead".into(),
                gain_db: Some(-3.5),
                pan: Some(0.25),
                mute: None,
                solo: Some(true),
                bus_id: None,
            },
        )
        .unwrap();
        apply_command(
            &mut proj,
            Actor::Human,
            AudioCommand::UpsertTrackFx {
                track_id: "lead".into(),
                slot: FxSlot {
                    id: "eq1".into(),
                    kind: "eq3".into(),
                    bypassed: false,
                    sidechain_source: None,
                    asset_path: None,
                    params: Default::default(),
                },
            },
        )
        .unwrap();

        // Human re-mounting source preserves gain_db, pan, solo, and FX chain.
        apply_command(
            &mut proj,
            Actor::Human,
            AudioCommand::CreateTrack {
                track_id: "lead".into(),
                name: "Lead Updated".into(),
                source: SoundSource::BasicSynth {
                    waveform: BasicSynthWaveform::PulseSquare,
                    adsr: Adsr::default(),
                    cutoff: 0.7,
                    params: Default::default(),
                },
                bus_id: None,
            },
        )
        .unwrap();
        let tr = &proj.tracks["lead"];
        assert!((tr.gain_db - (-3.5)).abs() < 1e-4);
        assert!((tr.pan - 0.25).abs() < 1e-4);
        assert!(tr.solo);
        assert_eq!(tr.fx.len(), 1);

        // HardLock on a descendant parameter blocks Agent DeleteTrack, CreateTrack, AND AutomationLane bypass.
        apply_command(
            &mut proj,
            Actor::Human,
            AudioCommand::SetLock {
                path: "track.lead.inst.cutoff".into(),
                mode: LockMode::HardLock,
            },
        )
        .unwrap();
        let del_out = apply_command(
            &mut proj,
            Actor::Agent,
            AudioCommand::DeleteTrack {
                track_id: "lead".into(),
            },
        )
        .unwrap();
        assert!(
            !del_out.applied,
            "descendant HardLock must block DeleteTrack"
        );
        assert!(proj.tracks.contains_key("lead"));

        let auto_out = apply_command(
            &mut proj,
            Actor::Agent,
            AudioCommand::UpsertAutomationLane {
                lane: AutomationLane {
                    id: "l1".into(),
                    target: "track.lead.inst.cutoff".into(),
                    bypassed: false,
                    points: vec![AutomationPoint {
                        beat: 0.0,
                        value: 0.1,
                        curve: AutomationCurve::Linear,
                    }],
                },
            },
        )
        .unwrap();
        assert!(
            !auto_out.applied,
            "HardLock on target param must block UpsertAutomationLane bypass"
        );

        // u32::MAX clip repeats terminates immediately past end_beat, and >900s render cap bails cleanly.
        apply_command(
            &mut proj,
            Actor::Human,
            AudioCommand::UpsertPattern {
                pattern: Pattern {
                    id: "p".into(),
                    length_beats: 4.0,
                    steps_per_beat: 4,
                    events: vec![],
                    automation: Default::default(),
                },
            },
        )
        .unwrap();
        apply_command(
            &mut proj,
            Actor::Human,
            AudioCommand::PlaceClip {
                track_id: "lead".into(),
                pattern_id: "p".into(),
                start_beat: 0.0,
                repeats: u32::MAX,
            },
        )
        .unwrap();
        let tmp = std::env::temp_dir().join("s3_lock_test");
        let _ = std::fs::create_dir_all(&tmp);
        let ok_render = render_project(
            &proj,
            &RenderOptions {
                start_beat: 0.0,
                end_beat: 2.0,
                render_stems: false,
            },
            &tmp,
        )
        .unwrap();
        assert_eq!(ok_render.total_frames, 48_000);
        let too_long = render_project(
            &proj,
            &RenderOptions {
                start_beat: 0.0,
                end_beat: 5_000.0,
                render_stems: false,
            },
            &tmp,
        );
        assert!(too_long.is_err(), ">900s render must be rejected");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
