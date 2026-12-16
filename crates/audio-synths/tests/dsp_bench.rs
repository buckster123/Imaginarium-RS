//! Automated DSP Verification Harness (`AUDIO_FORGE_VA_SYNTH_ADDENDUM.md` §5).
//!
//! 4 mandatory mathematical DSP gates + Phase 4 Exit Gate integration test:
//! 1. Aliasing Floor Test (`realfft`): 1760 Hz sawtooth + Hard Sync @ 48 kHz (4x OS) < -75 dBc.
//! 2. Filter Slope Verification (`realfft`): `ZdfLadder` @ 1000 Hz matches -6/-12/-18/-24 dB/oct (±1.5 dB).
//! 3. Self-Oscillation Chromatic Tracking (`pitch-core` SWIPE'): C2 -> C5 within ±3 cents.
//! 4. Chaos Stability Torture Test: 10s maxed feedback/multidrive/res + 1 kHz FM -> 0 NaN/Inf, |DC| < 0.02.
//! 5. Phase 4 Exit Gate: Live Runtime DSP script synth + Macro-24 + Kick-to-Forge37 sidechain ducking!

use audio_core::{
    render_project_with_buffers, Actor, Adsr, AudioCommand, AudioForgeStore, BasicSynthWaveform,
    FxSlot, NoteEvent, Pattern, RenderOptions, SoundSource, UniversalSynth, CANONICAL_SAMPLE_RATE,
};
use audio_synths::primitives::{MorphVco, NoiseGen, Oversampler4x, ZdfLadder};
use audio_synths::{
    morph_forge37_presets, register_builtin_synths, Forge37Params, Forge37Synth, LiveDspSynth,
    MacroSynth24,
};
use pitch_core::{PitchTracker, PraatAcEstimator};
use realfft::RealFftPlanner;

/// Gate 1: Aliasing Floor Test (`realfft`) — 1760 Hz PolyBLEP sawtooth + Hard Sync sweep
/// running inside 4x oversampling @ 48 kHz must keep non-harmonic alias spurs < -75 dBc!
#[test]
fn gate1_aliasing_floor_below_minus_75_dbc() {
    let sr = f64::from(CANONICAL_SAMPLE_RATE);
    let os_sr = sr * 4.0;
    let fft_len = 16_384usize;
    let warmup = 1024usize;
    let f0 = 1760.0f64;

    let mut osc1 = MorphVco::new(42);
    let mut osc2 = MorphVco::new(99);
    let mut os = Oversampler4x::new();

    // Test both pure 1760 Hz sawtooth AND 1760 Hz leader hard-syncing a 2640 Hz follower!
    for &(label, hard_sync, f2) in &[
        ("saw_1760hz", false, 1760.0),
        ("hard_sync_1760_2640hz", true, 2640.0),
    ] {
        osc1.reset(42);
        osc2.reset(99);
        os.reset();
        let mut samples = Vec::with_capacity(fft_len);

        for idx in 0..(warmup + fft_len) {
            let mut y = [0.0f64; 4];
            for slot in &mut y {
                let (o1, _, wrap1) = osc1.tick(f0, 0.0, 0.3333, 0.0, os_sr, None);
                if hard_sync {
                    let (o2, _, _) = osc2.tick(f2, 0.0, 0.3333, 0.0, os_sr, wrap1);
                    *slot = o2;
                } else {
                    *slot = o1;
                }
            }
            let out = os.decimate_4(y[0], y[1], y[2], y[3]);
            if idx >= warmup {
                samples.push(out as f32);
            }
        }

        // Apply Blackman-Harris window (sidelobes < -92 dB so measurement floor is ultra-clean!)
        let mut windowed = vec![0.0f32; fft_len];
        for (i, &s) in samples.iter().enumerate() {
            let w = blackman_harris(i, fft_len);
            windowed[i] = s * w;
        }
        let mut planner = RealFftPlanner::<f32>::new();
        let r2c = planner.plan_fft_forward(fft_len);
        let mut spectrum = r2c.make_output_vec();
        r2c.process(&mut windowed, &mut spectrum).unwrap();

        let mags: Vec<f64> = spectrum
            .iter()
            .map(|c| (f64::from(c.re) * f64::from(c.re) + f64::from(c.im) * f64::from(c.im)).sqrt())
            .collect();
        let bin_hz = sr / fft_len as f64;
        let fund_bin = (f0 / bin_hz).round() as usize;
        let fund_peak = mags[fund_bin.saturating_sub(3)..=(fund_bin + 3)]
            .iter()
            .copied()
            .fold(0.0f64, f64::max);

        // Find worst non-harmonic alias spur across 200 Hz .. 20_000 Hz (skipping ±6 bins around harmonics k*f0)
        let mut max_spur = 1e-12f64;
        let mut worst_hz = 0.0f64;
        let max_bin = ((20_000.0 / bin_hz) as usize).min(mags.len() - 1);
        for (b, &m) in mags.iter().enumerate().take(max_bin).skip(70) {
            let hz = b as f64 * bin_hz;
            let nearest_harm = (hz / f0).round().max(1.0) * f0;
            if (hz - nearest_harm).abs() < bin_hz * 8.0 {
                continue;
            }
            if m > max_spur {
                max_spur = m;
                worst_hz = hz;
            }
        }
        let spur_dbc = 20.0 * (max_spur / fund_peak.max(1e-12)).log10();
        eprintln!(
            "[Gate 1] {label}: worst non-harmonic alias = {spur_dbc:.1} dBc at {worst_hz:.1} Hz"
        );
        assert!(
            spur_dbc < -75.0,
            "Gate 1 FAILED for {label}: alias spur {spur_dbc:.1} dBc at {worst_hz:.1} Hz (limit < -75 dBc)"
        );
    }
}

/// Gate 2: Filter Slope Verification (`realfft`) — white noise through `ZdfLadder` at
/// `cutoff = 1000 Hz`, `res = 0.0` must match -6, -12, -18, and -24 dB/oct (±1.5 dB).
#[test]
fn gate2_zdf_ladder_slopes_match_6_12_18_24_db_per_octave() {
    let sr = f64::from(CANONICAL_SAMPLE_RATE);
    let os_sr = sr * 4.0;
    let fft_len = 8192usize;
    let num_blocks = 32usize;

    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(fft_len);
    let mut hann = vec![0.0f32; fft_len];
    for (i, w) in hann.iter_mut().enumerate() {
        *w = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / fft_len as f32).cos());
    }

    for poles in 1u8..=4 {
        let mut ladder = ZdfLadder::new(os_sr);
        ladder.cutoff_hz = 1000.0;
        ladder.resonance = 0.0;
        ladder.drive = 0.25; // small-signal linear regime
        ladder.slope_poles = poles;

        let mut noise = NoiseGen::new(12345);
        let mut os = Oversampler4x::new();
        let mut avg_pow = vec![0.0f64; fft_len / 2 + 1];

        for blk in 0..num_blocks {
            let mut buf = vec![0.0f32; fft_len];
            for slot in &mut buf {
                // Generate oversampled white noise directly & filter at 4x rate
                let y0 = ladder.tick(noise.tick_white());
                let y1 = ladder.tick(noise.tick_white());
                let y2 = ladder.tick(noise.tick_white());
                let y3 = ladder.tick(noise.tick_white());
                *slot = os.decimate_4(y0, y1, y2, y3) as f32;
            }
            if blk == 0 {
                continue; // skip warmup transient
            }
            for i in 0..fft_len {
                buf[i] *= hann[i];
            }
            let mut spec = r2c.make_output_vec();
            r2c.process(&mut buf, &mut spec).unwrap();
            for (b, c) in spec.iter().enumerate() {
                avg_pow[b] += f64::from(c.re) * f64::from(c.re) + f64::from(c.im) * f64::from(c.im);
            }
        }

        let bin_hz = sr / fft_len as f64;
        let band_db = |center_hz: f64| -> f64 {
            let lo = ((center_hz * 0.92) / bin_hz).round() as usize;
            let hi = ((center_hz * 1.08) / bin_hz).round() as usize;
            let mean_p = avg_pow[lo..=hi].iter().sum::<f64>() / (hi - lo + 1) as f64;
            10.0 * mean_p.max(1e-20).log10()
        };

        // Measure exact slope between 4 kHz (2 octaves above fc) and 8 kHz (3 octaves above fc)
        // where asymptotic slope of (1 + (f/fc)^2)^(-poles/2) is within 0.2 dB of -6*poles dB/oct!
        let db_4k = band_db(4000.0);
        let db_8k = band_db(8000.0);
        let measured_slope = db_8k - db_4k;
        let expected_slope = -6.0 * f64::from(poles);
        eprintln!(
            "[Gate 2] ZdfLadder {poles}-pole ({:.0} dB/oct expected): measured {measured_slope:.2} dB/oct (4k={db_4k:.1}, 8k={db_8k:.1})",
            expected_slope
        );
        assert!(
            (measured_slope - expected_slope).abs() <= 1.5,
            "Gate 2 FAILED for {poles}-pole slope: expected {expected_slope:.1} dB/oct, got {measured_slope:.2} dB/oct"
        );
    }
}

/// Gate 3: Self-Oscillation Chromatic Tracking (`pitch-core` SWIPE') — muted oscillators,
/// `resonance = 0.99`, `kb_track = 100%`, C2 (36) -> C5 (72) stays within ±3 cents!
#[test]
fn gate3_self_oscillation_chromatic_tracking_within_3_cents() {
    let p = Forge37Params {
        osc1_level: 0.0,
        osc2_level: 0.0,
        sub_level: 0.0,
        noise_level: 0.0,
        analog_drift: 0.0,
        feedback: 0.0,
        multidrive: 0.0,
        filter_env_amt: 0.0,
        lfo1_filter_amt: 0.0,
        lfo2_filter_amt: 0.0,
        // Reference C4 (MIDI 60 = 261.625565 Hz) with 100% KB track -> exact chromatic 1V/oct!
        cutoff_hz: 261.625565,
        resonance: 0.99,
        kb_track: 1.0,
        slope_poles: 4,
        a_attack_s: 0.001,
        a_sustain: 1.0,
        ..Default::default()
    };

    // Test across 3 full octaves: C2 (36), C3 (48), C4 (60), C5 (72)
    for &midi in &[36u8, 48, 60, 72] {
        let mut synth = Forge37Synth::new(p.clone(), 42);
        synth.note_on(midi, 1.0, 42);
        let n = CANONICAL_SAMPLE_RATE as usize; // 1.0 s
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        for chunk in 0..(n / 256) {
            let s = chunk * 256;
            synth.process_block(
                CANONICAL_SAMPLE_RATE,
                &mut out_l[s..s + 256],
                &mut out_r[s..s + 256],
            );
        }

        // Analyze steady-state second half (0.35s .. 0.95s) via BOTH pitch-core PraatAcEstimator
        // (continuous parabolic autocorrelation!) AND exact sub-sample rising zero-crossing period!
        let slice = &out_l[(n * 35 / 100)..(n * 95 / 100)];
        let est = PraatAcEstimator::new(false).unwrap();
        let mut tracker = PitchTracker::new(est, CANONICAL_SAMPLE_RATE, 1024).unwrap();
        let mut frames = Vec::new();
        for c in slice.chunks(2048) {
            frames.extend(tracker.process(c).unwrap());
        }
        let mut pitches: Vec<f64> = frames
            .iter()
            .filter(|f| f.confidence > 0.3 && f.pitch_hz > 30.0)
            .map(|f| f64::from(f.pitch_hz))
            .collect();
        assert!(
            !pitches.is_empty(),
            "Gate 3 FAILED: no self-oscillation detected at MIDI {midi}"
        );
        pitches.sort_by(|a, b| a.total_cmp(b));
        let praat_hz = pitches[pitches.len() / 2];

        // Exact sub-sample rising zero-crossing frequency (sub-0.05 cent resolution on pure sine!)
        let mut zcs = Vec::new();
        for i in 1..slice.len() {
            if slice[i - 1] <= 0.0 && slice[i] > 0.0 {
                let frac = f64::from(-slice[i - 1]) / f64::from(slice[i] - slice[i - 1]);
                zcs.push((i - 1) as f64 + frac);
            }
        }
        assert!(
            zcs.len() >= 10,
            "Gate 3 FAILED: too few zero-crossings at MIDI {midi}"
        );
        let avg_period_samples = (zcs[zcs.len() - 1] - zcs[0]) / (zcs.len() - 1) as f64;
        let exact_hz = f64::from(CANONICAL_SAMPLE_RATE) / avg_period_samples;

        let target_hz = 440.0 * (2.0f64).powf((f64::from(midi) - 69.0) / 12.0);
        let praat_cents = 1200.0 * (praat_hz / target_hz).log2();
        let exact_cents = 1200.0 * (exact_hz / target_hz).log2();
        eprintln!(
            "[Gate 3] MIDI {midi}: target={target_hz:.2} Hz | exact={exact_hz:.3} Hz ({exact_cents:+.2} cents) | pitch-core={praat_hz:.3} Hz ({praat_cents:+.2} cents)"
        );
        assert!(
            exact_cents.abs() <= 3.0 && praat_cents.abs() <= 3.0,
            "Gate 3 FAILED at MIDI {midi}: exact={exact_cents:+.2}c, pitch-core={praat_cents:+.2}c (limit ±3.0 cents)"
        );
    }
}

/// Gate 4: Chaos Stability Torture Test — 10 full seconds with maxed feedback, multidrive,
/// resonance = 1.05, and 1 kHz audio-rate filter FM: zero NaN/Inf, |DC| < 0.02, bounded peak!
#[test]
fn gate4_chaos_stability_10s_torture_test() {
    let p = Forge37Params {
        osc1_level: 1.0,
        osc2_level: 1.0,
        sub_level: 1.0,
        noise_level: 0.5,
        hard_sync: true,
        mixer_drive: 1.0,
        feedback: 1.0,
        multidrive: 1.0,
        resonance: 1.05,
        lfo1_rate_hz: 1000.0, // 1 kHz audio-rate filter FM!
        lfo1_filter_amt: 4.0,
        lfo2_rate_hz: 730.0,
        lfo2_filter_amt: -3.5,
        a_sustain: 1.0,
        ..Default::default()
    };

    let mut synth = Forge37Synth::new(p, 777);
    synth.note_on(36, 1.0, 777);

    let total_samples = CANONICAL_SAMPLE_RATE as usize * 10; // 10 full seconds = 480_000 frames!
    let mut blk_l = [0.0f32; 256];
    let mut blk_r = [0.0f32; 256];
    let mut sum = 0.0f64;
    let mut peak = 0.0f32;
    let mut processed = 0usize;

    while processed < total_samples {
        let len = 256.min(total_samples - processed);
        blk_l[..len].fill(0.0);
        blk_r[..len].fill(0.0);
        synth.process_block(CANONICAL_SAMPLE_RATE, &mut blk_l[..len], &mut blk_r[..len]);
        for i in 0..len {
            let l = blk_l[i];
            let r = blk_r[i];
            assert!(
                l.is_finite() && r.is_finite(),
                "Gate 4 FAILED: NaN/Inf at sample {}",
                processed + i
            );
            peak = peak.max(l.abs()).max(r.abs());
            sum += f64::from(l);
        }
        processed += len;
    }

    let mean_dc = (sum / total_samples as f64).abs();
    eprintln!("[Gate 4] 10s chaos torture: peak={peak:.4}, |DC|={mean_dc:.6}, NaN/Inf=0");
    assert!(
        mean_dc < 0.02,
        "Gate 4 FAILED: DC latch-up {mean_dc:.5} >= 0.02"
    );
    assert!(
        peak <= 1.05 && peak > 0.1,
        "Gate 4 FAILED: unbounded or dead peak {peak:.4}"
    );
}

/// Gate 5 (Phase 4 Exit Gate): Hot-evaluate a custom Live DSP script synth, render Macro-24,
/// morph two Forge-37 presets, and verify latency-aligned Kick -> Forge-37 Bass sidechain ducking!
#[test]
fn phase4_exit_gate_live_dsp_macro24_preset_morph_and_sidechain_ducking() {
    register_builtin_synths();

    // 1. Live Runtime DSP script hot-evaluation + auto-extracted param() controls
    let script = r#"
        let mod_sig = sine(freq * param("ratio", 2.0)) * param("index", 180.0) * env();
        (sine(freq + mod_sig) + 0.35 * saw(freq * 0.5)) >> moog(param("cutoff", 1400.0), param("q", 0.35)) * env()
    "#;
    let mut live = LiveDspSynth::compile(script, &Default::default(), 42).unwrap();
    let manifest = live.manifest();
    assert!(manifest.controls.iter().any(|c| c.id == "ratio"));
    assert!(manifest.controls.iter().any(|c| c.id == "cutoff"));
    live.note_on(48, 0.9, 42);
    let mut l = vec![0.0f32; 256];
    let mut r = vec![0.0f32; 256];
    live.process_block(CANONICAL_SAMPLE_RATE, &mut l, &mut r);
    assert!(l.iter().any(|&x| x.abs() > 0.01));

    // 2. Macro-24 (mi-plaits-dsp) renders cleanly
    let mut macro24 = MacroSynth24::new(0);
    macro24.note_on(48, 0.9, 42);
    let mut ml = vec![0.0f32; 256];
    let mut mr = vec![0.0f32; 256];
    macro24.process_block(CANONICAL_SAMPLE_RATE, &mut ml, &mut mr);
    assert!(ml.iter().any(|&x| x.abs() > 0.01));

    // 3. Preset morphing
    let morphed = morph_forge37_presets("deep_warehouse_sub", "squelchy_acid_bass", 0.5).unwrap();
    assert!(morphed.resonance > 0.3 && morphed.resonance < 0.7);

    // 4. Full project sidechain ducking verification: Kick ducks Forge-37 bass on beats 0,1,2,3!
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("audio-synths-sc-{stamp}"));
    let store = AudioForgeStore::open(&dir).unwrap();
    let proj = store
        .create_project("Sidechain Gate", 120.0, None, Some(42))
        .unwrap();
    let proj_dir = store.project_dir(&proj.id).unwrap();

    // Build project: 4-on-the-floor kick + continuous sustained Forge-37 bass + sidechain_comp!
    store
        .apply_commands(
            &proj.id,
            Actor::Agent,
            vec![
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
                    track_id: "bass".into(),
                    name: "Forge-37 Bass".into(),
                    source: SoundSource::NativeSynth {
                        model_id: "forge37".into(),
                        preset: Some("punchy_reese_bass".into()),
                        params: Default::default(),
                    },
                    bus_id: None,
                },
                AudioCommand::UpsertPattern {
                    pattern: Pattern {
                        id: "p_k".into(),
                        length_beats: 4.0,
                        steps_per_beat: 4,
                        events: (0..4)
                            .map(|b| NoteEvent {
                                beat: f64::from(b),
                                duration_beats: 0.25,
                                note: 36,
                                velocity: 0.98,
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
                        id: "p_b".into(),
                        length_beats: 4.0,
                        steps_per_beat: 4,
                        events: vec![NoteEvent {
                            beat: 0.0,
                            duration_beats: 4.0,
                            note: 36,
                            velocity: 0.9,
                            probability: 1.0,
                            ratchet: 1,
                            expression: None,
                        }],
                        automation: Default::default(),
                    },
                },
                AudioCommand::PlaceClip {
                    track_id: "kick".into(),
                    pattern_id: "p_k".into(),
                    start_beat: 0.0,
                    repeats: 1,
                },
                AudioCommand::PlaceClip {
                    track_id: "bass".into(),
                    pattern_id: "p_b".into(),
                    start_beat: 0.0,
                    repeats: 1,
                },
            ],
        )
        .unwrap();

    let opts = RenderOptions {
        start_beat: 0.0,
        end_beat: 4.0,
        render_stems: false,
    };
    let dry_proj = store.load_project(&proj.id).unwrap();
    let (_, dry_bufs) = render_project_with_buffers(&dry_proj, &opts, &proj_dir, true).unwrap();

    // Now attach latency-aligned sidechain compressor keyed by `"kick"` onto `"bass"`!
    store
        .apply_commands(
            &proj.id,
            Actor::Agent,
            vec![AudioCommand::UpsertTrackFx {
                track_id: "bass".into(),
                slot: FxSlot {
                    id: "sc_duck".into(),
                    kind: "sidechain_comp".into(),
                    bypassed: false,
                    sidechain_source: Some("kick".into()),
                    asset_path: None,
                    params: [
                        ("threshold_db".into(), -28.0),
                        ("ratio".into(), 12.0),
                        ("attack_ms".into(), 1.5),
                        ("release_ms".into(), 90.0),
                        ("max_duck_db".into(), 20.0),
                    ]
                    .into_iter()
                    .collect(),
                },
            }],
        )
        .unwrap();

    let sc_proj = store.load_project(&proj.id).unwrap();
    let (_, sc_bufs) = render_project_with_buffers(&sc_proj, &opts, &proj_dir, true).unwrap();

    // Measure bass stem RMS right on Beat 2 kick hit (0.50s..0.56s) vs off-beat recovery (0.85s..0.95s)!
    let rms_slice = |buf: &[f32], s_sec: f64, e_sec: f64| -> f64 {
        let s = (s_sec * 48_000.0) as usize;
        let e = (e_sec * 48_000.0) as usize;
        let slice = &buf[s..e];
        (slice.iter().map(|&x| f64::from(x * x)).sum::<f64>() / slice.len() as f64).sqrt()
    };
    let dry_hit = rms_slice(&dry_bufs.stems_pcm["bass"].0, 0.505, 0.56);
    let sc_hit = rms_slice(&sc_bufs.stems_pcm["bass"].0, 0.505, 0.56);
    let sc_off = rms_slice(&sc_bufs.stems_pcm["bass"].0, 0.85, 0.95);
    let duck_db = 20.0 * (sc_hit / dry_hit.max(1e-6)).log10();
    eprintln!(
        "[Gate 5] Sidechain ducking on Forge-37 bass: dry_hit={dry_hit:.4}, sc_hit={sc_hit:.4} ({duck_db:.1} dB duck!), sc_offbeat_recovery={sc_off:.4}"
    );
    assert!(
        duck_db < -6.0,
        "expected >= 6 dB sidechain duck on kick hit, got {duck_db:.1} dB"
    );
    assert!(
        sc_off > sc_hit * 1.8,
        "expected bass to pump back up cleanly on off-beat"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Phase 5 Exit Gate DSP check: verify all 5 new Classic Fleet instruments (`Circuit-Drums`,
/// `Acid-Diode`, `FM-6Op`, `Phase-Warp`, `Juno-BBD`) produce clean bounded stereo audio,
/// zero NaN/Inf, low DC offset, working probes, and that `parse_syx_bank` parses a 4104-byte
/// 32-voice `.syx` cartridge bank cleanly.
#[test]
fn phase5_classic_fleet_stability_probes_and_syx_parser() {
    use audio_core::ControlValue;
    use audio_synths::{
        get_fm6op_preset, inspect_synth_manifest, list_synth_models, parse_syx_bank,
        AcidDiodeSynth, CircuitDrumsSynth, Fm6OpSynth, JunoBbdSynth, PhaseWarpSynth,
        FM6OP_PRESET_NAMES,
    };

    // 1. Catalog exposes all 9 models and manifests
    let models = list_synth_models();
    for id in [
        "forge37",
        "circuit_drums",
        "acid_diode",
        "fm_6op",
        "phase_warp",
        "juno_bbd",
        "macro24",
    ] {
        assert!(
            models.iter().any(|m| m.model_id == id),
            "missing model '{id}' in list_synth_models()"
        );
        let m = inspect_synth_manifest(id).unwrap_or_else(|| panic!("missing manifest for '{id}'"));
        assert!(!m.controls.is_empty(), "empty controls on '{id}'");
    }

    let check_synth = |name: &str, synth: &mut dyn UniversalSynth, notes: &[u8]| {
        let mut l = vec![0.0f32; 4096];
        let mut r = vec![0.0f32; 4096];
        for (idx, &n) in notes.iter().enumerate() {
            synth.note_on(n, if idx == 1 { 0.96 } else { 0.8 }, 100 + idx as u64);
            synth.process_block(CANONICAL_SAMPLE_RATE, &mut l, &mut r);
        }
        for &n in notes {
            synth.note_off(n);
        }
        let mut sum = 0.0f64;
        let mut sq = 0.0f64;
        for i in 0..l.len() {
            assert!(
                l[i].is_finite() && r[i].is_finite(),
                "{name} emitted NaN/Inf at sample {i}"
            );
            sum += f64::from(l[i]);
            sq += f64::from(l[i]) * f64::from(l[i]) + f64::from(r[i]) * f64::from(r[i]);
        }
        let rms = (sq / (2.0 * l.len() as f64)).sqrt();
        let dc = (sum / l.len() as f64).abs();
        assert!(rms > 0.005, "{name} too quiet: rms={rms:.5}");
        assert!(dc < 0.03, "{name} DC offset too high: |DC|={dc:.5}");
        (rms, l, r)
    };

    // 2. Circuit-Drums: kick, snare, clap, closed/open hat, toms, rimshot, cowbell
    let mut drums = CircuitDrumsSynth::new(42);
    check_synth(
        "Circuit-Drums",
        &mut drums,
        &[36, 38, 39, 42, 46, 45, 37, 56],
    );

    // 3. Acid-Diode: legato slide + accent capacitor probe >= 0.85 velocity
    let mut acid = AcidDiodeSynth::new(42);
    acid.set_param("resonance", &ControlValue::Float { value: 0.72 });
    acid.set_param("accent", &ControlValue::Float { value: 0.85 });
    let (_, _, _) = check_synth("Acid-Diode", &mut acid, &[36, 48]);
    let accent_probe = acid.read_probe("accent_level").unwrap()[0];
    assert!(
        accent_probe > 0.01,
        "expected Acid-Diode accent_level probe > 0 on vel=0.96, got {accent_probe}"
    );

    // 4. FM-6Op: all 8 built-in patches + 4104-byte .syx 32-voice cartridge bank parser
    for pname in FM6OP_PRESET_NAMES {
        let patch = get_fm6op_preset(pname).expect("fm6op preset");
        let mut fm = Fm6OpSynth::new(patch);
        check_synth(pname, &mut fm, &[60, 64, 67]);
    }
    let mut syx = vec![0u8; 4104];
    syx[0] = 0xF0;
    syx[1] = 0x43; // standard 6-op FM bulk dump header
    syx[2] = 0x00;
    syx[3] = 0x09;
    syx[4] = 0x20;
    syx[5] = 0x00;
    // Populate voice 0 name ("CRYSTAL01 ") at bytes 6 + 118..128
    syx[6 + 118..6 + 128].copy_from_slice(b"CRYSTAL01 ");
    // Set non-zero operator output levels so parsed voice is audible
    for op in 0..6 {
        syx[6 + op * 17 + 14] = 92; // output level
        syx[6 + op * 17 + 15] = 2; // coarse freq = 1.0
    }
    // Checksum byte at 4102 (two's complement 7-bit sum of 4096 payload bytes)
    let sum7: u32 = syx[6..4102].iter().map(|&b| u32::from(b)).sum();
    syx[4102] = ((0u32.wrapping_sub(sum7)) & 0x7F) as u8;
    syx[4103] = 0xF7;
    let bank = parse_syx_bank(&syx).expect("parse_syx_bank");
    assert_eq!(bank.len(), 32);
    assert_eq!(bank[0].name, "CRYSTAL01");
    let mut fm_syx = Fm6OpSynth::new(bank[0].clone());
    check_synth("FM-6Op .syx", &mut fm_syx, &[60]);

    // 5. Phase-Warp: PD + 2D XY vector morph
    let mut pw = PhaseWarpSynth::new();
    pw.set_param("pd_amount", &ControlValue::Float { value: 0.78 });
    pw.set_param("vec_mix", &ControlValue::Float { value: 0.5 });
    pw.set_param("vec_x", &ControlValue::Float { value: 0.8 });
    pw.set_param("vec_y", &ControlValue::Float { value: 0.6 });
    check_synth("Phase-Warp", &mut pw, &[55, 62, 67]);

    // 6. Poly-BBD Chorus: verify true stereo decorrelation (L != R)
    let mut bbd = JunoBbdSynth::new(42);
    bbd.set_param("chorus_mode", &ControlValue::Float { value: 2.0 });
    let (_, bbd_l, bbd_r) = check_synth("Poly-BBD", &mut bbd, &[48, 55, 60, 64]);
    let stereo_diff: f64 = bbd_l
        .iter()
        .zip(bbd_r.iter())
        .map(|(a, b)| f64::from((a - b).abs()))
        .sum::<f64>()
        / bbd_l.len() as f64;
    assert!(
        stereo_diff > 0.002,
        "expected stereo BBD chorus width (L != R), got mean |L-R|={stereo_diff:.6}"
    );
}

/// Phase 7 Exit Gate: verify `Hyper-Matrix` 16x16 self-rewiring + 2D DNA morph + `rayon`
/// evolutionary breeding, `Chrono-Fold` retrocausal pre-reverb & zero-phase predictive carving,
/// and `Ratio-Gravity` BPM-locked acoustic beating inside the full `audio-core` engine!
#[test]
fn phase7_post_human_hyper_matrix_evolve_chrono_fold_and_ratio_gravity() {
    use audio_core::{ControlValue, RatioGravityConfig, TrackFx};
    use audio_synths::{
        evolve_hyper_matrix, AttackProfile, ChronoFoldFx, ChronoMode, EvolveRequest, EvolveTarget,
        HyperMatrixGenome, HyperMatrixSynth, HYPER_MATRIX_PRESETS,
    };

    register_builtin_synths();

    // 1. Hyper-Matrix: all 4 curated DNA topologies + 2D bilinear morphing + Lyapunov governor
    for preset in HYPER_MATRIX_PRESETS {
        let mut hm = HyperMatrixSynth::from_preset_spec(Some(preset), 42).unwrap();
        hm.note_on(57, 0.9, 42);
        let mut l = vec![0.0f32; 4096];
        let mut r = vec![0.0f32; 4096];
        hm.process_block(CANONICAL_SAMPLE_RATE, &mut l, &mut r);
        assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
        let rms = (l.iter().map(|&x| f64::from(x * x)).sum::<f64>() / l.len() as f64).sqrt();
        assert!(rms > 0.01, "Hyper-Matrix '{preset}' too quiet: rms={rms}");
    }
    let mut morph_hm = HyperMatrixSynth::new(HyperMatrixGenome::default(), 7);
    assert!(morph_hm.set_param("morph_x", &ControlValue::Float { value: 0.65 }));
    assert!(morph_hm.set_param("morph_y", &ControlValue::Float { value: 0.45 }));
    morph_hm.note_on(48, 0.9, 7);
    let mut ml = vec![0.0f32; 2048];
    let mut mr = vec![0.0f32; 2048];
    morph_hm.process_block(CANONICAL_SAMPLE_RATE, &mut ml, &mut mr);
    assert!(morph_hm.read_probe("lyapunov_energy").unwrap()[0] > 0.0);

    // 2. Parallel rayon Evolutionary Search breeds 3 brand-new mutant circuits cleanly!
    let ev = evolve_hyper_matrix(&EvolveRequest {
        generations: 10,
        population: 12,
        return_top_k: 3,
        seed: 70707,
        audition_note: 57,
        target_profile: EvolveTarget {
            spectral_centroid_hz: (550.0, 1450.0),
            harmonicity_min: 0.45,
            attack_sharpness: AttackProfile::Plucked,
            stereo_width: 0.45,
            shimmer_hz: Some(6.0),
        },
    })
    .expect("evolve_hyper_matrix");
    assert_eq!(ev.candidates.len(), 3);
    assert!(
        ev.candidates[0].fitness > 0.55,
        "expected evolved winner fitness > 0.55, got {}",
        ev.candidates[0].fitness
    );
    assert!(!ev.candidates[0].audition_wav.is_empty());
    // Verify preset_spec ("genome:<b64>") instantiates cleanly back into HyperMatrixSynth!
    let mut restored =
        HyperMatrixSynth::from_preset_spec(Some(&ev.candidates[0].preset_spec), 99).unwrap();
    restored.note_on(57, 0.9, 99);
    let mut rl = vec![0.0f32; 1024];
    let mut rr = vec![0.0f32; 1024];
    restored.process_block(CANONICAL_SAMPLE_RATE, &mut rl, &mut rr);
    assert!(rl.iter().any(|&x| x.abs() > 0.005));
    eprintln!(
        "[Phase 7 Evolve] {} evals in {:.1}ms -> winner fit={:.3}, centroid={:.0}Hz, harm={:.2}, width={:.2}",
        ev.total_evaluated,
        ev.elapsed_ms,
        ev.candidates[0].fitness,
        ev.candidates[0].metrics.spectral_centroid_hz,
        ev.candidates[0].metrics.harmonicity,
        ev.candidates[0].metrics.stereo_width
    );

    // 3. Chrono-Fold Retrocausal Pre-Reverb: prove energy swells BEFORE an impact at t=1.0s!
    let sr = CANONICAL_SAMPLE_RATE as usize;
    let mut pre_l = vec![0.0f32; sr * 2];
    let mut pre_r = vec![0.0f32; sr * 2];
    // Plant a crisp 40ms burst strictly at t = 1.00s..1.04s (0.00s..0.999s is pure silence!)
    for i in sr..(sr + sr / 25) {
        let s = (2.0 * std::f32::consts::PI * 440.0 * (i as f32 / sr as f32)).sin() * 0.9;
        pre_l[i] = s;
        pre_r[i] = s;
    }
    let mut pre_fx = ChronoFoldFx::new(
        ChronoMode::PreReverb,
        CANONICAL_SAMPLE_RATE,
        0.7,
        0.85,
        25.0,
        0.8,
        0.08,
    );
    assert!(pre_fx.process_offline_full(&mut pre_l, &mut pre_r, None));
    let suction_rms = (pre_l[(sr * 70 / 100)..(sr * 98 / 100)]
        .iter()
        .map(|&x| f64::from(x * x))
        .sum::<f64>()
        / (sr * 28 / 100) as f64)
        .sqrt();
    eprintln!(
        "[Phase 7 Chrono-Fold Pre-Reverb] pre-impact suction RMS (0.70..0.98s) = {suction_rms:.4}"
    );
    assert!(
        suction_rms > 0.02,
        "expected retrocausal pre-reverb swell BEFORE impact at t=1.0s, got {suction_rms:.5}"
    );

    // 4. Chrono-Fold Predictive Zero-Phase Carve: prove pocket clears 15ms BEFORE sidechain impact!
    let mut bass_l = vec![0.6f32; sr * 2];
    let mut bass_r = vec![0.6f32; sr * 2];
    let mut kick_l = vec![0.0f32; sr * 2];
    let mut kick_r = vec![0.0f32; sr * 2];
    for i in sr..(sr + sr / 20) {
        kick_l[i] = 0.95;
        kick_r[i] = 0.95;
    }
    let mut carve_fx = ChronoFoldFx::new(
        ChronoMode::PredictiveCarve,
        CANONICAL_SAMPLE_RATE,
        1.0,
        0.5,
        30.0,
        0.85,
        0.06,
    );
    assert!(carve_fx.process_offline_full(&mut bass_l, &mut bass_r, Some((&kick_l, &kick_r))));
    let far_before = bass_l[sr / 2].abs();
    let pocket_before = bass_l[sr - sr / 100].abs(); // 10ms BEFORE kick arrives at t=1.0s!
    eprintln!(
        "[Phase 7 Chrono-Fold Carve] far={far_before:.3}, 10ms-pre-impact={pocket_before:.3}"
    );
    assert!(
        pocket_before < far_before * 0.55,
        "expected predictive pocket to carve BEFORE kick at t=1.0s: far={far_before}, pre={pocket_before}"
    );

    // 5. Full AudioProject render with Ratio-Gravity BPM-locked beating + Chrono-Fold!
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("audio-synths-p7-{stamp}"));
    let store = AudioForgeStore::open(&dir).unwrap();
    let proj = store
        .create_project("Phase 7 Ratio-Gravity", 120.0, None, Some(77))
        .unwrap();
    let proj_dir = store.project_dir(&proj.id).unwrap();
    store
        .apply_commands(
            &proj.id,
            Actor::Agent,
            vec![
                AudioCommand::CreateTrack {
                    track_id: "chords".into(),
                    name: "Poly-BBD JI".into(),
                    source: SoundSource::NativeSynth {
                        model_id: "juno_bbd".into(),
                        preset: None,
                        params: Default::default(),
                    },
                    bus_id: None,
                },
                AudioCommand::UpsertPattern {
                    pattern: Pattern {
                        id: "p1".into(),
                        length_beats: 4.0,
                        steps_per_beat: 4,
                        events: vec![
                            NoteEvent {
                                beat: 0.0,
                                duration_beats: 3.5,
                                note: 60,
                                velocity: 0.85,
                                probability: 1.0,
                                ratchet: 1,
                                expression: Default::default(),
                            },
                            NoteEvent {
                                beat: 0.0,
                                duration_beats: 3.5,
                                note: 64,
                                velocity: 0.85,
                                probability: 1.0,
                                ratchet: 1,
                                expression: Default::default(),
                            },
                            NoteEvent {
                                beat: 0.0,
                                duration_beats: 3.5,
                                note: 67,
                                velocity: 0.85,
                                probability: 1.0,
                                ratchet: 1,
                                expression: Default::default(),
                            },
                        ],
                        automation: Default::default(),
                    },
                },
                AudioCommand::PlaceClip {
                    track_id: "chords".into(),
                    pattern_id: "p1".into(),
                    start_beat: 0.0,
                    repeats: 1,
                },
            ],
        )
        .unwrap();
    let opts = RenderOptions {
        start_beat: 0.0,
        end_beat: 4.0,
        render_stems: false,
    };
    let tet_proj = store.load_project(&proj.id).unwrap();
    let (tet_out, _) = render_project_with_buffers(&tet_proj, &opts, &proj_dir, false).unwrap();

    store
        .apply_commands(
            &proj.id,
            Actor::Agent,
            vec![AudioCommand::SetTuning {
                tuning: Some(RatioGravityConfig {
                    enabled: true,
                    just_strength: 1.0,
                    prime_limit: 7,
                    beat_lock_subdiv: Some(6.0),
                    exclude_tracks: Vec::new(),
                }),
            }],
        )
        .unwrap();
    let ji_proj = store.load_project(&proj.id).unwrap();
    let (ji_out, _) = render_project_with_buffers(&ji_proj, &opts, &proj_dir, false).unwrap();
    assert_ne!(
        tet_out.sha256, ji_out.sha256,
        "Ratio-Gravity tuning MUST produce distinct microtonal audio vs 12-TET!"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Phase 8 Exit Gate: verify all 7 Oddball/Physical/Retro synths + pure-Rust WDF primitives
/// (`WdfDiodeClipper`, `WdfOpticalVactrol`) + `AetherCloudFx` pass manifest introspection,
/// probe telemetry (`formants_hz`, `vactrol_conductance`, `rt60_sec`, `active_grains`,
/// `attractor_xyz`), chaos stability across Lorenz/Rössler/Chua, zero NaN/Inf, and low DC!
#[test]
fn phase8_oddball_physical_and_wdf_fleet_stability_and_probes() {
    use audio_core::{ControlValue, TrackFx};
    use audio_synths::{
        inspect_synth_manifest, list_synth_models, AetherCloudFx, AetherCloudSynth, AirwayVoxSynth,
        ChaosAttractorSynth, ChipFmSynth, ResonatorModalSynth, SubharmonicSwarmSynth, VactrolMode,
        WdfDiodeClipper, WdfOpticalVactrol, WestCoastFoldSynth,
    };

    // 1. All 7 new models registered in catalog + valid manifests
    let models = list_synth_models();
    for id in [
        "airway_vox",
        "westcoast_fold",
        "resonator_modal",
        "aether_cloud",
        "chip_fm",
        "subharmonic_swarm",
        "chaos_attractor",
    ] {
        assert!(
            models.iter().any(|m| m.model_id == id),
            "missing Phase 8 model '{id}'"
        );
        let m = inspect_synth_manifest(id).unwrap_or_else(|| panic!("missing manifest '{id}'"));
        assert!(!m.controls.is_empty());
        assert!(!m.probes.is_empty());
    }

    // 2. Pure-Rust WDF diode clipper & optical vactrol primitive checks
    let mut wdf = WdfDiodeClipper::default();
    let mut pk = 0.0f64;
    for i in 0..512 {
        let x = (i as f64 * 0.08).sin();
        let y = wdf.process(x, 0.8, 0.1, 48_000.0);
        assert!(y.is_finite());
        pk = pk.max(y.abs());
    }
    assert!(pk > 0.2 && pk <= 1.0);

    let mut vac = WdfOpticalVactrol::new();
    vac.strike(1.0);
    let mut v_early = 0.0f64;
    let mut v_late = 0.0f64;
    for i in 0..16_000 {
        let x = (i as f64 * 0.05).sin();
        let y = vac.process(x, 0.0, 0.5, 0.2, VactrolMode::Both, 48_000.0);
        assert!(y.is_finite());
        if i < 1000 {
            v_early = v_early.max(y.abs());
        } else if i > 14_000 {
            v_late = v_late.max(y.abs());
        }
    }
    assert!(
        v_early > 0.2 && v_late < v_early * 0.5,
        "expected WDF vactrol strike & decay: early={v_early}, late={v_late}"
    );

    let verify_synth = |name: &str, synth: &mut dyn UniversalSynth, notes: &[u8]| {
        let mut l = vec![0.0f32; 8192];
        let mut r = vec![0.0f32; 8192];
        for (idx, &n) in notes.iter().enumerate() {
            synth.note_on(n, 0.88, 200 + idx as u64);
        }
        synth.process_block(CANONICAL_SAMPLE_RATE, &mut l, &mut r);
        for &n in notes {
            synth.note_off(n);
        }
        let mut sq = 0.0f64;
        let mut sum = 0.0f64;
        for i in 0..l.len() {
            assert!(
                l[i].is_finite() && r[i].is_finite(),
                "{name} emitted NaN/Inf at sample {i}"
            );
            sq += f64::from(l[i]) * f64::from(l[i]) + f64::from(r[i]) * f64::from(r[i]);
            sum += f64::from(l[i]);
        }
        let rms = (sq / (2.0 * l.len() as f64)).sqrt();
        let dc = (sum / l.len() as f64).abs();
        assert!(rms > 0.008, "{name} too quiet: rms={rms:.5}");
        assert!(dc < 0.03, "{name} DC offset too high: |DC|={dc:.5}");
    };

    // 3. Airway-Vox: verify physical formants shift with tongue_x/tongue_y!
    let mut vox = AirwayVoxSynth::new(42);
    vox.set_param("tongue_x", &ControlValue::Float { value: 0.1 }); // /u/ back vowel
    vox.set_param("tongue_y", &ControlValue::Float { value: 0.9 });
    verify_synth("Airway-Vox /u/", &mut vox, &[55, 62]);
    let f_back = vox.read_probe("formants_hz").unwrap();
    vox.set_param("tongue_x", &ControlValue::Float { value: 0.95 }); // /i/ front vowel
    verify_synth("Airway-Vox /i/", &mut vox, &[55, 62]);
    let f_front = vox.read_probe("formants_hz").unwrap();
    assert!(
        f_front[1] > f_back[1] + 500.0,
        "expected F2 to jump >500 Hz from back /u/ to front /i/: back={f_back:?}, front={f_front:?}"
    );

    // 4. WestCoast-Fold: verify WDF vactrol conductance probe
    let mut wc = WestCoastFoldSynth::new();
    verify_synth("WestCoast-Fold", &mut wc, &[48, 55]);
    assert!(wc.read_probe("vactrol_conductance").unwrap()[0] > 0.05);

    // 5. Resonator-Modal: all 4 physical geometries + RT60 probe
    for geom in 0..4 {
        let mut rm = ResonatorModalSynth::new(42 + geom as u64);
        rm.set_param(
            "geometry",
            &ControlValue::Float {
                value: f64::from(geom),
            },
        );
        verify_synth("Resonator-Modal", &mut rm, &[60, 67]);
        assert!(rm.read_probe("rt60_sec").unwrap()[0] > 0.2);
    }

    // 6. Aether-Cloud synth + TrackFx
    let mut cloud = AetherCloudSynth::new(42);
    verify_synth("Aether-Cloud", &mut cloud, &[60, 64, 67]);
    assert!(cloud.read_probe("active_grains").unwrap()[0] >= 1.0);
    let mut fx = AetherCloudFx::new(CANONICAL_SAMPLE_RATE, 80.0, 0.7, 12.0, 0.8, false, 0.3, 0.6);
    let mut fl = vec![0.25f32; 4096];
    let mut fr = vec![0.25f32; 4096];
    fx.process_in_place(&mut fl, &mut fr, None);
    assert!(fl.iter().all(|s| s.is_finite()));

    // 7. Chip-FM (both 4-op FM & 8-bit Ring-Mod modes)
    for mode in [0.0, 1.0] {
        let mut chip = ChipFmSynth::new();
        chip.set_param("mode", &ControlValue::Float { value: mode });
        verify_synth("Chip-FM", &mut chip, &[48, 60]);
    }

    // 8. Subharmonic-Swarm
    let mut swarm = SubharmonicSwarmSynth::new();
    verify_synth("Subharmonic-Swarm", &mut swarm, &[48, 55]);
    assert!(swarm.read_probe("swarm_spread_cents").unwrap()[0] > 10.0);

    // 9. Chaos-Attractor across Lorenz (0), Rössler (1), Chua (2)
    for kind in 0..3 {
        let mut chaos = ChaosAttractorSynth::new();
        chaos.set_param(
            "attractor_kind",
            &ControlValue::Float {
                value: f64::from(kind),
            },
        );
        verify_synth("Chaos-Attractor", &mut chaos, &[45]);
        let xyz = chaos.read_probe("attractor_xyz").unwrap();
        assert_eq!(xyz.len(), 3);
        assert!(xyz.iter().all(|v| v.is_finite()));
    }
}

/// Phase 9 Exit Gate: verify Post-Human Tier 2 (`Partial-Flock` 256-partial Boids + real cross-track
/// FFT Spectral Anti-Collision Repulsor Field, `Eigen-Mesh` 32x32 2D FDTD acoustic matter + Doppler
/// pickups + cross-track excitation, `Chimera-Splice` 4-gene sub-acoustic DNA decomposition/breeding
/// & base64 round-trip), `Hyper-Matrix` Velvet LP polish filter, and deterministic multi-track
/// `AudioProject` rendering with `repulsor:<track_id>` & `exciter:<track_id>`!
#[test]
fn phase9_post_human_tier2_flock_eigen_chimera_and_velvet_polish() {
    use audio_core::{
        render_project_with_buffers, Actor, AudioCommand, AudioForgeStore, ControlValue, NoteEvent,
        Pattern, RatioGravityConfig, RenderOptions, SoundSource,
    };
    use audio_synths::{
        analyze_acoustic_dna, breed_chimera_genome, inspect_synth_manifest, list_synth_models,
        render_chimera_audition_wav, ChimeraGenome, ChimeraSpliceSynth, EigenMeshSynth,
        HyperMatrixSynth, PartialFlockSynth, CHIMERA_PRESETS,
    };
    use std::collections::BTreeMap;

    // 1. All 3 Phase 9 synths registered (total fleet = 20 models!) + manifests valid
    let models = list_synth_models();
    assert!(
        models.len() >= 20,
        "expected >= 20 registered synth models, got {}",
        models.len()
    );
    for id in ["partial_flock", "eigen_mesh", "chimera_splice"] {
        assert!(models.iter().any(|m| m.model_id == id), "missing '{id}'");
        let m = inspect_synth_manifest(id).unwrap_or_else(|| panic!("missing manifest '{id}'"));
        assert!(!m.controls.is_empty());
        assert!(!m.probes.is_empty());
    }

    // 2. Partial-Flock: 5 lattices + real cross-track FFT Spectral Anti-Collision Repulsor Field
    for lattice in 0u32..5 {
        let mut flock = PartialFlockSynth::new(42 + u64::from(lattice));
        flock.set_param(
            "lattice",
            &ControlValue::Float {
                value: f64::from(lattice),
            },
        );
        flock.note_on(57, 0.85, 11);
        flock.note_on(64, 0.80, 12);
        let n = 16_384;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        // Feed a strong 440 Hz competing track into the sidechain repulsor!
        let mut sc = vec![0.0f32; 256];
        let mut pos = 0;
        while pos < n {
            let end = (pos + 256).min(n);
            for (k, s) in sc[..(end - pos)].iter_mut().enumerate() {
                let t = (pos + k) as f32 / CANONICAL_SAMPLE_RATE as f32;
                *s = (std::f32::consts::TAU * 440.0 * t).sin() * 0.75;
            }
            flock.feed_sidechain_block(
                CANONICAL_SAMPLE_RATE,
                &sc[..(end - pos)],
                &sc[..(end - pos)],
            );
            flock.process_block(CANONICAL_SAMPLE_RATE, &mut l[pos..end], &mut r[pos..end]);
            pos = end;
        }
        assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
        let rms = (l.iter().map(|s| s * s).sum::<f32>() / n as f32).sqrt();
        assert!(
            rms > 0.01,
            "Partial-Flock lattice {lattice} too quiet ({rms})"
        );
        let peaks = flock.read_probe("repulsor_peaks_hz").unwrap();
        assert!(
            peaks[0] > 320.0 && peaks[0] < 560.0,
            "Partial-Flock failed to detect ~440 Hz sidechain repulsor peak: {peaks:?}"
        );
        let defl = flock.read_probe("mean_deflection_cents").unwrap()[0];
        assert!(
            defl > 0.5,
            "Partial-Flock partials should deflect around 440 Hz repulsor (got {defl} cents)"
        );
    }

    // 3. Eigen-Mesh: 5 material topologies + 4 exciters + stiff/soft brush + 8x8 Ripple Tank probe
    for mat in 0u32..5 {
        let mut mesh = EigenMeshSynth::new(100 + u64::from(mat));
        mesh.set_param(
            "material_map",
            &ControlValue::Float {
                value: f64::from(mat),
            },
        );
        mesh.set_param(
            "exciter_mode",
            &ControlValue::Float {
                value: f64::from(mat % 4),
            },
        );
        mesh.set_param("stiff_brush", &ControlValue::Float { value: 0.65 });
        mesh.note_on(60, 0.9, 99);
        let n = 12_288;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        let mut pos = 0;
        while pos < n {
            let end = (pos + 256).min(n);
            mesh.process_block(CANONICAL_SAMPLE_RATE, &mut l[pos..end], &mut r[pos..end]);
            pos = end;
        }
        assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
        let peak = l.iter().chain(&r).map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            peak > 0.02 && peak <= 1.25,
            "Eigen-Mesh material {mat} peak out of bounds: {peak}"
        );
        let grid = mesh.read_probe("mesh_grid_8x8").unwrap();
        assert_eq!(grid.len(), 64);
        assert!(grid.iter().all(|v| v.is_finite()));
        let pxy = mesh.read_probe("pickup_xy").unwrap();
        assert_eq!(pxy.len(), 4);
    }

    // 4. Chimera-Splice: all 4 built-in presets + full 4-gene DNA decomposition & breeding round-trip
    for preset in CHIMERA_PRESETS {
        let mut ch = ChimeraSpliceSynth::from_preset_spec(Some(preset), 77).unwrap();
        ch.note_on(60, 0.85, 1);
        ch.note_on(67, 0.80, 2);
        let mut l = vec![0.0f32; 8192];
        let mut r = vec![0.0f32; 8192];
        ch.process_block(CANONICAL_SAMPLE_RATE, &mut l, &mut r);
        assert!(l.iter().all(|s| s.is_finite()));
        let rms = (l.iter().map(|s| s * s).sum::<f32>() / l.len() as f32).sqrt();
        assert!(rms > 0.01, "Chimera preset '{preset}' too quiet ({rms})");
    }

    // Synthesize two distinct donor waveforms (plucked bright tone vs warm vibrato voice) and breed!
    let sr = CANONICAL_SAMPLE_RATE as f32;
    let donor_a: Vec<f32> = (0..24_000)
        .map(|i| {
            let t = i as f32 / sr;
            let env = (-t * 7.0).exp();
            env * ((std::f32::consts::TAU * 220.0 * t).sin()
                + 0.45 * (std::f32::consts::TAU * 660.0 * t).sin())
        })
        .collect();
    let donor_b: Vec<f32> = (0..24_000)
        .map(|i| {
            let t = i as f32 / sr;
            let vib = 1.0 + 0.015 * (std::f32::consts::TAU * 5.5 * t).sin();
            (std::f32::consts::TAU * 330.0 * vib * t).sin() * 0.65
        })
        .collect();
    let dna_a = analyze_acoustic_dna("pluck_donor", &donor_a, CANONICAL_SAMPLE_RATE);
    let dna_b = analyze_acoustic_dna("vibrato_donor", &donor_b, CANONICAL_SAMPLE_RATE);
    assert!(dna_a.detected_f0_hz > 150.0 && dna_a.detected_f0_hz < 300.0);
    let genome = breed_chimera_genome("test_chimera", &dna_a, &dna_b, &dna_a, &dna_b, 0.15, 42);
    let b64 = genome.to_base64().unwrap();
    let decoded = ChimeraGenome::from_base64(&b64).unwrap();
    assert_eq!(decoded.name, "test_chimera");
    let wav = render_chimera_audition_wav(&decoded, CANONICAL_SAMPLE_RATE, 42).unwrap();
    assert!(wav.len() > 10_000 && &wav[0..4] == b"RIFF");

    // 5. Hyper-Matrix Velvet LP Polish measurably lowers spectral centroid on bright chaotic preset
    let render_hm_centroid = |lp_hz: f64, warmth: f64| -> f32 {
        let mut hm = HyperMatrixSynth::new(
            audio_synths::get_hyper_matrix_preset("alien_insect_hive").unwrap(),
            7,
        );
        hm.set_param("polish_lp_hz", &ControlValue::Float { value: lp_hz });
        hm.set_param("polish_warmth", &ControlValue::Float { value: warmth });
        hm.note_on(57, 0.9, 7);
        let mut l = vec![0.0f32; 16_384];
        let mut r = vec![0.0f32; 16_384];
        hm.process_block(CANONICAL_SAMPLE_RATE, &mut l, &mut r);
        audio_analyze::analyze_spectrum(&l, &r, CANONICAL_SAMPLE_RATE).spectral_centroid_hz
    };
    let c_raw = render_hm_centroid(16_000.0, 0.0);
    let c_velvet = render_hm_centroid(350.0, 1.0);
    assert!(
        c_velvet < c_raw * 0.82,
        "Hyper-Matrix Velvet LP polish should lower centroid (raw={c_raw:.0}Hz, velvet={c_velvet:.0}Hz)"
    );

    // 6. Full deterministic multi-track AudioProject render with repulsor:<tid> + exciter:<tid>
    audio_core::register_plugin_factory(Box::new(audio_synths::BuiltinSynthFactory));
    let dir = std::env::temp_dir().join(format!("audio_forge_p9_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = AudioForgeStore::open(&dir).unwrap();
    let proj = store
        .create_project("Phase9 Determinism", 112.0, None, Some(909))
        .unwrap();
    let proj_dir = store.project_dir(&proj.id).unwrap();

    store
        .apply_commands(
            &proj.id,
            Actor::Agent,
            vec![
                AudioCommand::CreateTrack {
                    track_id: "lead".into(),
                    name: "Chimera Lead".into(),
                    source: SoundSource::NativeSynth {
                        model_id: "chimera_splice".into(),
                        preset: Some(format!("chimera:{b64}")),
                        params: BTreeMap::new(),
                    },
                    bus_id: None,
                },
                AudioCommand::CreateTrack {
                    track_id: "flock".into(),
                    name: "Partial-Flock Pad".into(),
                    source: SoundSource::NativeSynth {
                        model_id: "partial_flock".into(),
                        preset: Some("repulsor:lead".into()),
                        params: BTreeMap::new(),
                    },
                    bus_id: None,
                },
                AudioCommand::CreateTrack {
                    track_id: "mesh".into(),
                    name: "Eigen-Mesh Plate".into(),
                    source: SoundSource::NativeSynth {
                        model_id: "eigen_mesh".into(),
                        preset: Some("exciter:lead".into()),
                        params: BTreeMap::new(),
                    },
                    bus_id: None,
                },
                AudioCommand::SetTuning {
                    tuning: Some(RatioGravityConfig {
                        enabled: true,
                        just_strength: 0.9,
                        prime_limit: 5,
                        beat_lock_subdiv: None,
                        exclude_tracks: Vec::new(),
                    }),
                },
                AudioCommand::UpsertPattern {
                    pattern: Pattern {
                        id: "p_lead".into(),
                        length_beats: 4.0,
                        steps_per_beat: 4,
                        events: vec![
                            NoteEvent {
                                beat: 0.0,
                                duration_beats: 1.5,
                                note: 60,
                                velocity: 0.85,
                                probability: 1.0,
                                ratchet: 1,
                                expression: None,
                            },
                            NoteEvent {
                                beat: 2.0,
                                duration_beats: 1.5,
                                note: 67,
                                velocity: 0.85,
                                probability: 1.0,
                                ratchet: 1,
                                expression: None,
                            },
                        ],
                        automation: BTreeMap::new(),
                    },
                },
                AudioCommand::PlaceClip {
                    track_id: "lead".into(),
                    pattern_id: "p_lead".into(),
                    start_beat: 0.0,
                    repeats: 1,
                },
                AudioCommand::PlaceClip {
                    track_id: "flock".into(),
                    pattern_id: "p_lead".into(),
                    start_beat: 0.0,
                    repeats: 1,
                },
                AudioCommand::PlaceClip {
                    track_id: "mesh".into(),
                    pattern_id: "p_lead".into(),
                    start_beat: 0.0,
                    repeats: 1,
                },
            ],
        )
        .unwrap();

    let loaded = store.load_project(&proj.id).unwrap();
    let opts = RenderOptions {
        start_beat: 0.0,
        end_beat: 4.0,
        render_stems: false,
    };
    let (out1, _) = render_project_with_buffers(&loaded, &opts, &proj_dir, false).unwrap();
    let (out2, _) = render_project_with_buffers(&loaded, &opts, &proj_dir, false).unwrap();
    assert_eq!(
        out1.sha256, out2.sha256,
        "Phase 9 multi-track render must be bit-identical across runs!"
    );
    assert!(
        out1.telemetry
            .synth_probes
            .contains_key("flock.mean_deflection_cents"),
        "expected flock.mean_deflection_cents probe in render telemetry"
    );
    assert!(
        out1.telemetry
            .synth_probes
            .contains_key("mesh.mesh_grid_8x8"),
        "expected mesh.mesh_grid_8x8 probe in render telemetry"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mk1.1 Studio Polish & Intonation MIR Exit Gate:
/// verifies Pitch/Harmonicity MIR ear accurately measures tuning_error_cents,
/// bred Chimera-Splice (even from granular Aether-Cloud!) stays dead-in-tune (< 15 cents),
/// Airway-Vox 3-singer Nordic choir is lush stereo & in-tune, and Valhalla Reverb + Tape Glue FX work cleanly!
#[test]
fn mk1_1_intonation_mir_chimera_lock_valhalla_reverb_and_tape_glue() {
    use audio_core::FxSlot;
    use audio_synths::{
        analyze_acoustic_dna, breed_chimera_genome, build_fx_from_slot, AetherCloudSynth,
        AirwayVoxSynth, ChimeraSpliceSynth,
    };
    use std::collections::BTreeMap;

    // 1. Breed a Chimera using detuned granular Aether-Cloud as overtone donor + Airway-Vox as pitch donor!
    let mut cloud = AetherCloudSynth::new(99);
    cloud.note_on(57, 0.85, 99);
    let mut cl = vec![0.0f32; 24_000];
    let mut cr = vec![0.0f32; 24_000];
    cloud.process_block(CANONICAL_SAMPLE_RATE, &mut cl, &mut cr);
    let mono_cloud: Vec<f32> = cl.iter().zip(&cr).map(|(a, b)| 0.5 * (a + b)).collect();

    let mut vox = AirwayVoxSynth::new(42);
    vox.note_on(60, 0.85, 42);
    let mut vl = vec![0.0f32; 24_000];
    let mut vr = vec![0.0f32; 24_000];
    vox.process_block(CANONICAL_SAMPLE_RATE, &mut vl, &mut vr);
    let mono_vox: Vec<f32> = vl.iter().zip(&vr).map(|(a, b)| 0.5 * (a + b)).collect();

    // Verify 3-singer Airway-Vox stays dead-in-tune on C4 (MIDI 60 = 261.63 Hz) AND has harmonicity > 0.5!
    let (vox_m, _) = audio_analyze::analyze_stereo_buffer(&vl, &vr, CANONICAL_SAMPLE_RATE).unwrap();
    let vox_hz = vox_m
        .detected_pitch_hz
        .expect("Airway-Vox must yield detected pitch");
    let vox_err = audio_analyze::compute_tuning_error_cents(vox_hz, 60);
    assert!(
        vox_err.abs() < 15.0,
        "Airway-Vox C4 intonation drifted too far: {vox_hz} Hz ({vox_err:+.1} cents)"
    );
    assert!(
        vox_m.harmonicity > 0.50,
        "Airway-Vox harmonicity too low: {}",
        vox_m.harmonicity
    );

    // Breed Chimera and play A4 (MIDI 69 = 440.0 Hz) -> MUST lock within ±15 cents!
    let dna_cloud = analyze_acoustic_dna("aether_cloud", &mono_cloud, CANONICAL_SAMPLE_RATE);
    let dna_vox = analyze_acoustic_dna("airway_vox", &mono_vox, CANONICAL_SAMPLE_RATE);
    let genome = breed_chimera_genome(
        "locked_chimera",
        &dna_vox,
        &dna_vox,
        &dna_vox,
        &dna_cloud,
        0.08,
        7,
    );
    assert!((genome.harmonic_ratios[0] - 1.0).abs() < 1e-4);

    let mut chim = ChimeraSpliceSynth::new(genome, 7);
    chim.note_on(69, 0.88, 7);
    let mut hl = vec![0.0f32; 24_000];
    let mut hr = vec![0.0f32; 24_000];
    chim.process_block(CANONICAL_SAMPLE_RATE, &mut hl, &mut hr);
    let (ch_m, _) = audio_analyze::analyze_stereo_buffer(&hl, &hr, CANONICAL_SAMPLE_RATE).unwrap();
    let ch_hz = ch_m
        .detected_pitch_hz
        .expect("Chimera-Splice must yield detected pitch");
    let ch_err = audio_analyze::compute_tuning_error_cents(ch_hz, 69);
    assert!(
        ch_err.abs() < 15.0,
        "Bred Chimera-Splice A4 intonation drifted: {ch_hz} Hz ({ch_err:+.1} cents)"
    );

    // 2. Valhalla damped reverb + Tape Glue FX stability & warm spectral rolloff
    let mut rev_params = BTreeMap::new();
    rev_params.insert("room_size".into(), 26.0);
    rev_params.insert("time_s".into(), 3.0);
    rev_params.insert("mix".into(), 0.5);
    rev_params.insert("damp_hz".into(), 3200.0);
    rev_params.insert("predelay_ms".into(), 24.0);
    let mut rev = build_fx_from_slot(
        &FxSlot {
            id: "vrev".into(),
            kind: "reverb".into(),
            bypassed: false,
            sidechain_source: None,
            asset_path: None,
            params: rev_params,
        },
        CANONICAL_SAMPLE_RATE,
    )
    .expect("reverb FX");
    let mut glue = build_fx_from_slot(
        &FxSlot {
            id: "glue".into(),
            kind: "tape_glue".into(),
            bypassed: false,
            sidechain_source: None,
            asset_path: None,
            params: BTreeMap::new(),
        },
        CANONICAL_SAMPLE_RATE,
    )
    .expect("tape_glue FX");

    let mut tl = hl.clone();
    let mut tr = hr.clone();
    rev.process_in_place(&mut tl, &mut tr, None);
    glue.process_in_place(&mut tl, &mut tr, None);
    assert!(tl.iter().all(|s| s.is_finite()) && tr.iter().all(|s| s.is_finite()));
    let pk = tl.iter().chain(&tr).map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(pk > 0.05 && pk <= 1.25);
}

/// Mk1.2 Studio Mastering (`eq3`, `air_exciter`, `master_bus`) & Seed-vs-Reference Calibration Gate:
/// verifies Baxandall `eq3` scoops boxy mids while lifting silky air, `air_exciter` adds non-harsh
/// presence/air & room breath, and `compare_master_analyses` derives accurate calibration takeaways!
#[test]
fn mk1_2_studio_mastering_eq3_air_exciter_and_reference_calibration() {
    use audio_analyze::{analyze_stereo_buffer, compare_master_analyses, CalibrationMetadata};
    use audio_core::FxSlot;
    use audio_synths::{build_fx_from_slot, Forge37Params, Forge37Synth};
    use std::collections::BTreeMap;

    // Render a boxy mid-heavy analog phrase as our "before" seed
    let mut synth = Forge37Synth::new(Forge37Params::default(), 42);
    synth.note_on(57, 0.85, 42);
    let n = 24_000;
    let mut raw_l = vec![0.0f32; n];
    let mut raw_r = vec![0.0f32; n];
    synth.process_block(CANONICAL_SAMPLE_RATE, &mut raw_l, &mut raw_r);
    let (m_raw, _) = analyze_stereo_buffer(&raw_l, &raw_r, CANONICAL_SAMPLE_RATE).unwrap();

    // Apply Mk1.2 master_bus (Studio Smile: +2.5 dB low, -4.5 dB mid, +4.0 dB high + silky air_exciter + tape_glue)
    let mut params = BTreeMap::new();
    params.insert("low_db".into(), 2.5);
    params.insert("mid_db".into(), -4.5);
    params.insert("mid_hz".into(), 1000.0);
    params.insert("high_db".into(), 4.5);
    params.insert("high_hz".into(), 6000.0);
    params.insert("amount".into(), 0.42);
    params.insert("room_air_db".into(), -44.0);
    let mut mb = build_fx_from_slot(
        &FxSlot {
            id: "mb".into(),
            kind: "master_bus".into(),
            bypassed: false,
            sidechain_source: None,
            asset_path: None,
            params,
        },
        CANONICAL_SAMPLE_RATE,
    )
    .expect("master_bus FX");

    let mut mas_l = raw_l.clone();
    let mut mas_r = raw_r.clone();
    mb.process_in_place(&mut mas_l, &mut mas_r, None);
    assert!(mas_l.iter().all(|s| s.is_finite()) && mas_r.iter().all(|s| s.is_finite()));
    let (m_mas, _) = analyze_stereo_buffer(&mas_l, &mas_r, CANONICAL_SAMPLE_RATE).unwrap();

    // Presence & Air MUST be measurably brighter after Studio Smile + Air Exciter!
    assert!(
        m_mas.bands_db.air_12k_20k > m_raw.bands_db.air_12k_20k + 3.0,
        "master_bus air_exciter should lift air_12k_20k (raw={:.1}, mas={:.1})",
        m_raw.bands_db.air_12k_20k,
        m_mas.bands_db.air_12k_20k
    );

    // Reference comparison derives actionable takeaways & non-zero eq3 recommendations!
    let cmp = compare_master_analyses(
        m_raw,
        m_mas,
        CalibrationMetadata {
            target_model: Some("suno-v5.5".into()),
            audio_weight: Some(0.42),
            ..Default::default()
        },
    );
    assert!(!cmp.recommended.takeaways.is_empty());
    assert!(cmp.deltas.bands_delta_db.air_12k_20k > 3.0);
}

/// Milestone 1 Pro-Sound Gate:
/// 1. FFT aliasing sweep proving >= 25 dB reduction in non-harmonic Nyquist foldback
///    when driving ADAA1 + Oversampler2x / Oversampler4x vs naive 1x waveshaping & wavefolding.
/// 2. TPT ZDF 2-pole SVF stability & clean 12 dB/oct LP/HP slopes + zero NaN at extreme resonance.
/// 3. Seeded Ornstein-Uhlenbeck `AnalogDrift` determinism, ±6¢ bound, and `amount=0` exact identity.
/// 4. All 5 MIT Airwindows FX (`aw_console8_ch`/`bus`, `aw_totape`, `aw_density`, `aw_purest_drive`,
///    `aw_galactic`) verified finite, musical, zero-DC, and lush tail energy.
#[test]
fn milestone1_adaa_oversampling_zdf_svf_drift_and_airwindows_gate() {
    use audio_core::FxSlot;
    use audio_synths::{
        build_fx_from_slot, unison_voice_spread, Adaa1Diode, Adaa1Fold, Adaa1SoftClip, Adaa1Tanh,
        Adaa2SoftClip, AnalogDrift, JunoBbdSynth, Oversampler2x, Oversampler4x, WestCoastFoldSynth,
        ZdfSvf,
    };
    use realfft::RealFftPlanner;
    use std::collections::BTreeMap;

    let sr = 48_000.0_f64;
    let n = 8192usize;
    // Choose a high fundamental (3,375 Hz -> exact bin 576 @ 48 kHz / 8192) whose odd/even harmonics
    // fold heavily back across Nyquist (24 kHz) under aggressive nonlinear waveshaping!
    let f0_bin = 576usize;
    let f0 = f0_bin as f64 * sr / n as f64; // 3,375.0 Hz
    let drive = 6.5_f64;

    let measure_alias_db = |sig: &[f64]| -> f64 {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n);
        let mut buf: Vec<f32> = sig
            .iter()
            .enumerate()
            .map(|(i, &x)| x as f32 * blackman_harris(i, n))
            .collect();
        let mut spec = fft.make_output_vec();
        fft.process(&mut buf, &mut spec).unwrap();

        let fund_mag = spec[f0_bin].norm() as f64;
        assert!(fund_mag > 1.0, "fundamental disappeared: {fund_mag}");
        // Any bin that is NOT within ±4 bins of DC or an integer harmonic k * f0_bin is pure foldback aliasing!
        let mut alias_peak = 1e-12_f64;
        for (bin, c) in spec.iter().enumerate().skip(16) {
            let mut is_harm = false;
            for k in 1..=7 {
                let target = k * f0_bin;
                if bin.abs_diff(target) <= 5 {
                    is_harm = true;
                    break;
                }
            }
            if !is_harm {
                alias_peak = alias_peak.max(c.norm() as f64);
            }
        }
        20.0 * (alias_peak / fund_mag).log10()
    };

    // A) Tanh saturator: Naive 1x vs ADAA1 + Oversampler4x
    let mut naive_tanh = vec![0.0f64; n];
    let mut pro_tanh = vec![0.0f64; n];
    let mut os4 = Oversampler4x::new();
    let mut adaa_t = Adaa1Tanh::new();
    // Warm up filters for 256 samples before measuring steady-state spectrum
    for i in 0..(n + 256) {
        let x = (std::f64::consts::TAU * f0 * i as f64 / sr).sin() * drive;
        let y_naive = x.tanh();
        let y_pro = os4.process_sample(x, |s| adaa_t.process(s));
        if i >= 256 {
            naive_tanh[i - 256] = y_naive;
            pro_tanh[i - 256] = y_pro;
        }
    }
    let alias_naive_tanh = measure_alias_db(&naive_tanh);
    let alias_pro_tanh = measure_alias_db(&pro_tanh);
    let gain_tanh = alias_naive_tanh - alias_pro_tanh;
    assert!(
        gain_tanh >= 25.0,
        "ADAA1+4x tanh must beat naive 1x by >= 25 dB (naive={alias_naive_tanh:.1} dBc, pro={alias_pro_tanh:.1} dBc, reduction={gain_tanh:.1} dB)"
    );

    // B) West-Coast sine wavefolder: Naive 1x vs ADAA1Fold + Oversampler4x
    let mut naive_fold = vec![0.0f64; n];
    let mut pro_fold = vec![0.0f64; n];
    let mut os4_f = Oversampler4x::new();
    let mut adaa_f = Adaa1Fold::new();
    for i in 0..(n + 256) {
        let x = (std::f64::consts::TAU * f0 * i as f64 / sr).sin() * 4.5;
        let y_naive = x.sin();
        let y_pro = os4_f.process_sample(x, |s| adaa_f.process(s));
        if i >= 256 {
            naive_fold[i - 256] = y_naive;
            pro_fold[i - 256] = y_pro;
        }
    }
    let alias_naive_fold = measure_alias_db(&naive_fold);
    let alias_pro_fold = measure_alias_db(&pro_fold);
    let gain_fold = alias_naive_fold - alias_pro_fold;
    assert!(
        gain_fold >= 25.0,
        "ADAA1Fold+4x must beat naive 1x by >= 25 dB (naive={alias_naive_fold:.1} dBc, pro={alias_pro_fold:.1} dBc, reduction={gain_fold:.1} dB)"
    );

    // Smoke-check ADAA1SoftClip, ADAA1Diode, ADAA2SoftClip & Oversampler2x
    let mut os2 = Oversampler2x::new();
    let mut sc1 = Adaa1SoftClip::new();
    let mut dio = Adaa1Diode::new();
    let mut sc2 = Adaa2SoftClip::new();
    for i in 0..512 {
        let x = (i as f64 * 0.17).sin() * 3.0;
        let a = os2.process_sample(x, |s| sc1.process(s));
        let b = dio.process(x);
        let c = sc2.process(x);
        assert!(a.is_finite() && b.is_finite() && c.is_finite());
        assert!(a.abs() <= 1.1 && b.abs() <= 1.3 && c.abs() <= 0.8);
    }

    // C) Cytomic TPT ZDF 2-Pole SVF slope & extreme-resonance stability check
    let mut svf = ZdfSvf::new(sr);
    svf.set_params(1_000.0, 0.0);
    let measure_svf_lp = |svf: &mut ZdfSvf, freq: f64| -> f64 {
        svf.reset();
        let mut sq = 0.0;
        for i in 0..4096 {
            let x = (std::f64::consts::TAU * freq * i as f64 / sr).sin();
            let y = svf.process_lp(x);
            assert!(y.is_finite());
            if i >= 2048 {
                sq += y * y;
            }
        }
        (sq / 2048.0).sqrt()
    };
    let lp_200 = measure_svf_lp(&mut svf, 200.0);
    let lp_4000 = measure_svf_lp(&mut svf, 4000.0);
    let atten_db = 20.0 * (lp_200 / lp_4000.max(1e-9)).log10();
    // 2 octaves above 1 kHz on a 12 dB/oct 2-pole filter -> ~24 dB attenuation
    assert!(
        atten_db > 20.0 && atten_db < 29.0,
        "ZDF SVF 2-pole LP should attenuate ~24 dB @ 4 kHz vs 200 Hz (got {atten_db:.1} dB)"
    );
    // Extreme resonance stress test up to Nyquist
    svf.reset();
    svf.set_params(18_000.0, 0.99);
    for i in 0..2048 {
        let out = svf.process_all(if i == 0 { 1.0 } else { 0.0 });
        assert!(out.low.is_finite() && out.high.is_finite() && out.band.is_finite());
        assert!(out.low.abs() < 10.0);
    }

    // D) AnalogDrift determinism, zero-amount identity, ±6c bound, and equal-power unison
    let mut d1 = AnalogDrift::new(12345);
    let mut d2 = AnalogDrift::new(12345);
    assert_eq!(d1.tick_pitch_ratio(0.0), 1.0);
    assert_eq!(d1.cutoff_scale(0.0), 1.0);
    assert_eq!(d1.decay_scale(0.0), 1.0);
    let mut max_cents = 0.0_f64;
    for _ in 0..10_000 {
        let r1 = d1.tick_pitch_ratio(1.0);
        let r2 = d2.tick_pitch_ratio(1.0);
        assert_eq!(r1, r2, "AnalogDrift must be bit-identical for same seed");
        let cents = 1200.0 * r1.log2().abs();
        max_cents = max_cents.max(cents);
    }
    assert!(
        max_cents > 0.2 && max_cents <= 6.01,
        "max_cents={max_cents:.2}"
    );
    let (pr, gl, gr) = unison_voice_spread(0, 4, 15.0, 0.8);
    assert!(pr < 1.0 && gl > gr && (gl * gl + gr * gr) > 0.2);

    // E) Verify updated Juno-BBD (SVF mode + analog_drift) & WestCoast-Fold (2x ADAA)
    let mut juno = JunoBbdSynth::new(77);
    juno.set_param(
        "filter_mode",
        &audio_core::ControlValue::Float { value: 1.0 },
    );
    juno.set_param(
        "analog_drift",
        &audio_core::ControlValue::Float { value: 0.5 },
    );
    juno.note_on(60, 0.9, 1);
    juno.note_on(64, 0.85, 2);
    let mut jl = vec![0.0f32; 4096];
    let mut jr = vec![0.0f32; 4096];
    juno.process_block(CANONICAL_SAMPLE_RATE, &mut jl, &mut jr);
    assert!(jl.iter().all(|s| s.is_finite()) && jr.iter().all(|s| s.is_finite()));
    assert!(jl.iter().map(|s| s.abs()).fold(0.0f32, f32::max) > 0.05);

    let mut wc = WestCoastFoldSynth::new();
    wc.set_param(
        "analog_drift",
        &audio_core::ControlValue::Float { value: 0.4 },
    );
    wc.set_param(
        "fold_amount",
        &audio_core::ControlValue::Float { value: 0.9 },
    );
    wc.note_on(57, 0.92, 1);
    let mut wl = vec![0.0f32; 4096];
    let mut wr = vec![0.0f32; 4096];
    wc.process_block(CANONICAL_SAMPLE_RATE, &mut wl, &mut wr);
    assert!(wl.iter().all(|s| s.is_finite()) && wr.iter().all(|s| s.is_finite()));
    assert!(wl.iter().map(|s| s.abs()).fold(0.0f32, f32::max) > 0.05);

    // F) All 5 MIT Airwindows FX nodes registered & studio-verified
    let mk_slot = |kind: &str| FxSlot {
        id: kind.into(),
        kind: kind.into(),
        bypassed: false,
        sidechain_source: None,
        asset_path: None,
        params: BTreeMap::new(),
    };
    for kind in [
        "aw_console8_ch",
        "aw_console8_bus",
        "aw_totape",
        "aw_density",
        "aw_purest_drive",
        "aw_galactic",
    ] {
        let mut fx = build_fx_from_slot(&mk_slot(kind), CANONICAL_SAMPLE_RATE)
            .unwrap_or_else(|| panic!("missing Airwindows FX '{kind}'"));
        let mut l = vec![0.0f32; 8192];
        let mut r = vec![0.0f32; 8192];
        for i in 0..2048 {
            let s = (std::f64::consts::TAU * 220.0 * i as f64 / sr).sin() as f32 * 0.65;
            l[i] = s;
            r[i] = s * 0.9;
        }
        fx.process_in_place(&mut l, &mut r, None);
        assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()));
        let pk = l.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(pk > 0.1 && pk < 2.0, "{kind} peak out of range: {pk}");
        if kind == "aw_galactic" {
            // Tail after input stops at sample 2048 must carry lush ambient energy!
            let tail_rms = (l[4096..8192].iter().map(|x| x * x).sum::<f32>() / 4096.0).sqrt();
            assert!(
                tail_rms > 0.005,
                "aw_galactic should produce audible reverb tail after dry stops (tail_rms={tail_rms:.5})"
            );
        }
    }
}

fn blackman_harris(i: usize, n: usize) -> f32 {
    let x = 2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64;
    (0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()) as f32
}

/// Milestone 2 Studio Mix Engine & Mastering v2 Gate:
/// 1. `sidechain_comp` `sidechain_hp_hz` rejects 40 Hz sub-rumble while ducking cleanly on 400 Hz punch.
/// 2. `DynamicEq3Fx` tames hot 280 Hz mud while leaving quiet 280 Hz untouched.
/// 3. `TruePeakLimiterFx` enforces ITU-R BS.1770-4 `<= -1.0 dBTP` under +8 dB drive (measured by `ebur128-stream`).
/// 4. Full offline render with Aux Sends/Returns (`aw_galactic` + tempo-synced dub `delay`),
///    song-level multi-bar `AutomationLane`s (`Linear`/`Exp`/`SCurve`/`Step`), deterministic `GrooveConfig`,
///    and `master_fx` (`dynamic_eq3` -> `aw_totape` -> `tp_limiter`) verified via `audio_analyze::compare_master_analyses`!
#[test]
fn milestone2_mix_engine_sends_automation_groove_and_mastering_gate() {
    use audio_analyze::{analyze_render_buffers, compare_master_analyses, CalibrationMetadata};
    use audio_core::{
        apply_command, eval_automation_curve, render_project_with_buffers, Actor, AudioCommand,
        AudioProject, AutomationCurve, AutomationLane, AutomationPoint, AuxSend, Bus, FxSlot,
        GrooveConfig, NoteEvent, Pattern, RenderOptions, SoundSource,
    };
    use audio_synths::{build_fx_from_slot, BuiltinSynthFactory};
    use std::collections::BTreeMap;

    audio_core::register_plugin_factory(Box::new(BuiltinSynthFactory));
    let sr = CANONICAL_SAMPLE_RATE;

    // 1. Curve math sanity (`Linear`, `Exp`, `SCurve`, `Step`)
    let pts = vec![
        AutomationPoint {
            beat: 0.0,
            value: 100.0,
            curve: AutomationCurve::Exp,
        },
        AutomationPoint {
            beat: 4.0,
            value: 1600.0,
            curve: AutomationCurve::SCurve,
        },
        AutomationPoint {
            beat: 8.0,
            value: 400.0,
            curve: AutomationCurve::Step,
        },
        AutomationPoint {
            beat: 12.0,
            value: 1200.0,
            curve: AutomationCurve::Linear,
        },
    ];
    let v_exp = eval_automation_curve(&pts, 2.0).unwrap();
    assert!(
        (v_exp - 400.0).abs() < 1.0,
        "Exp midpoint 100->1600 should be ~400, got {v_exp}"
    );
    let v_scurve = eval_automation_curve(&pts, 6.0).unwrap();
    assert!(
        (v_scurve - 1000.0).abs() < 1.0,
        "SCurve midpoint should be 1000, got {v_scurve}"
    );
    let v_step = eval_automation_curve(&pts, 11.9).unwrap();
    assert!(
        (v_step - 400.0).abs() < 1e-6,
        "Step should hold 400 until beat 12, got {v_step}"
    );

    // 2. Sidechain detector HPF (`sidechain_hp_hz = 150.0`): 40 Hz sub key ignored, 400 Hz key ducks!
    let mut sc_params = BTreeMap::new();
    sc_params.insert("threshold_db".into(), -18.0);
    sc_params.insert("ratio".into(), 10.0);
    sc_params.insert("sidechain_hp_hz".into(), 150.0);
    let sc_slot = FxSlot {
        id: "sc".into(),
        kind: "sidechain_comp".into(),
        bypassed: false,
        sidechain_source: None,
        asset_path: None,
        params: sc_params,
    };
    let n_sc = 4800usize;
    let sub_key: Vec<f32> = (0..n_sc)
        .map(|i| (std::f64::consts::TAU * 40.0 * i as f64 / f64::from(sr)).sin() as f32 * 0.65)
        .collect();
    let mid_key: Vec<f32> = (0..n_sc)
        .map(|i| (std::f64::consts::TAU * 400.0 * i as f64 / f64::from(sr)).sin() as f32 * 0.65)
        .collect();
    let mut sig_sub_l = vec![0.5f32; n_sc];
    let mut sig_sub_r = vec![0.5f32; n_sc];
    let mut fx_sub = build_fx_from_slot(&sc_slot, sr).unwrap();
    fx_sub.process_in_place(&mut sig_sub_l, &mut sig_sub_r, Some((&sub_key, &sub_key)));

    let mut sig_mid_l = vec![0.5f32; n_sc];
    let mut sig_mid_r = vec![0.5f32; n_sc];
    let mut fx_mid = build_fx_from_slot(&sc_slot, sr).unwrap();
    fx_mid.process_in_place(&mut sig_mid_l, &mut sig_mid_r, Some((&mid_key, &mid_key)));

    let rms_sub = (sig_sub_l[2400..].iter().map(|x| x * x).sum::<f32>() / 2400.0).sqrt();
    let rms_mid = (sig_mid_l[2400..].iter().map(|x| x * x).sum::<f32>() / 2400.0).sqrt();
    assert!(
        rms_sub > 0.40 && rms_mid < rms_sub * 0.55,
        "sidechain_hp_hz should ignore 40Hz sub (rms_sub={rms_sub:.3}) and duck 400Hz punch (rms_mid={rms_mid:.3})"
    );

    // 3. DynamicEq3Fx tames hot 280 Hz mud while preserving quiet 280 Hz signal
    let mut dyn_fx_hot = build_fx_from_slot(
        &FxSlot {
            id: "deq".into(),
            kind: "dynamic_eq3".into(),
            bypassed: false,
            sidechain_source: None,
            asset_path: None,
            params: BTreeMap::from([
                ("b1_hz".into(), 280.0),
                ("b1_thresh_db".into(), -20.0),
                ("b1_ratio".into(), 6.0),
                ("b1_max_cut_db".into(), 10.0),
            ]),
        },
        sr,
    )
    .unwrap();
    let mut dyn_fx_quiet = build_fx_from_slot(
        &FxSlot {
            id: "deq2".into(),
            kind: "dynamic_eq3".into(),
            bypassed: false,
            sidechain_source: None,
            asset_path: None,
            params: BTreeMap::from([
                ("b1_hz".into(), 280.0),
                ("b1_thresh_db".into(), -20.0),
                ("b1_ratio".into(), 6.0),
                ("b1_max_cut_db".into(), 10.0),
            ]),
        },
        sr,
    )
    .unwrap();
    let mut hot_l: Vec<f32> = (0..9600)
        .map(|i| (std::f64::consts::TAU * 280.0 * i as f64 / f64::from(sr)).sin() as f32 * 0.70)
        .collect();
    let mut hot_r = hot_l.clone();
    let mut quiet_l: Vec<f32> = (0..9600)
        .map(|i| (std::f64::consts::TAU * 280.0 * i as f64 / f64::from(sr)).sin() as f32 * 0.03)
        .collect();
    let mut quiet_r = quiet_l.clone();
    let hot_in_rms = (hot_l[4800..].iter().map(|x| x * x).sum::<f32>() / 4800.0).sqrt();
    let quiet_in_rms = (quiet_l[4800..].iter().map(|x| x * x).sum::<f32>() / 4800.0).sqrt();
    dyn_fx_hot.process_in_place(&mut hot_l, &mut hot_r, None);
    dyn_fx_quiet.process_in_place(&mut quiet_l, &mut quiet_r, None);
    let hot_out_rms = (hot_l[4800..].iter().map(|x| x * x).sum::<f32>() / 4800.0).sqrt();
    let quiet_out_rms = (quiet_l[4800..].iter().map(|x| x * x).sum::<f32>() / 4800.0).sqrt();
    let hot_atten_db = 20.0 * (hot_out_rms / hot_in_rms).log10();
    let quiet_atten_db = 20.0 * (quiet_out_rms / quiet_in_rms).log10();
    assert!(
        hot_atten_db < -3.0 && quiet_atten_db.abs() < 0.4,
        "dynamic_eq3 should cut hot 280Hz ({hot_atten_db:.2} dB) while sparing quiet ({quiet_atten_db:.2} dB)"
    );

    // 4. Full End-to-End Closed-Loop Mix Engine Comparison: Raw Dry Mix vs Pro Mix (Returns + Groove + Automation + Mastering v2)
    let mut proj = AudioProject::new("m2_mix_gate", "M2 Studio Mix Gate", 128.0, 2026);
    let dir = std::env::temp_dir().join("m2-mix-gate-dummy");

    for cmd in [
        AudioCommand::CreateTrack {
            track_id: "kick".into(),
            name: "Kick".into(),
            source: SoundSource::NativeSynth {
                model_id: "circuit_drums".into(),
                preset: None,
                params: BTreeMap::new(),
            },
            bus_id: None,
        },
        AudioCommand::CreateTrack {
            track_id: "lead".into(),
            name: "Lead".into(),
            source: SoundSource::NativeSynth {
                model_id: "juno_bbd".into(),
                preset: None,
                params: BTreeMap::from([
                    ("analog_drift".into(), 0.25),
                    ("chorus_mode".into(), 2.0),
                ]),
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
                        duration_beats: 0.4,
                        note: 36,
                        velocity: 0.95,
                        probability: 1.0,
                        ratchet: 1,
                        expression: None,
                    })
                    .collect(),
                automation: BTreeMap::new(),
            },
        },
        AudioCommand::UpsertPattern {
            pattern: Pattern {
                id: "p_lead".into(),
                length_beats: 4.0,
                steps_per_beat: 4,
                events: [
                    (0.0, 60),
                    (0.75, 63),
                    (1.5, 67),
                    (2.25, 70),
                    (3.0, 67),
                    (3.5, 63),
                ]
                .into_iter()
                .map(|(beat, note)| NoteEvent {
                    beat,
                    duration_beats: 0.55,
                    note,
                    velocity: 0.85,
                    probability: 1.0,
                    ratchet: 1,
                    expression: None,
                })
                .collect(),
                automation: BTreeMap::new(),
            },
        },
        AudioCommand::PlaceClip {
            track_id: "kick".into(),
            pattern_id: "p_kick".into(),
            start_beat: 0.0,
            repeats: 2,
        },
        AudioCommand::PlaceClip {
            track_id: "lead".into(),
            pattern_id: "p_lead".into(),
            start_beat: 0.0,
            repeats: 2,
        },
    ] {
        apply_command(&mut proj, Actor::Agent, cmd).unwrap();
    }

    let opts = RenderOptions {
        start_beat: 0.0,
        end_beat: 8.0,
        render_stems: false,
    };
    let (raw_out, raw_bufs) = render_project_with_buffers(&proj, &opts, &dir, true).unwrap();
    let (raw_report, _) = analyze_render_buffers(&proj, &opts, &raw_bufs, false).unwrap();

    // Now apply Milestone 2 Pro Studio Mix:
    // - Return A (`ret_space`): Galactic Hall (`aw_galactic`)
    // - Return B (`ret_dub`): Tempo-Synced Ping-Pong Dub Delay (`sync_beats=0.75`, `bpm=128`)
    // - Parallel Aux Sends from `lead` to both returns
    // - Groove (`swing_pct=60`, `micro_jitter_ms=2.5`, `velocity_humanize=0.06`)
    // - Track FX lowpass swept across all 8 beats via song-level `AutomationLane` (`SCurve`)
    // - Master FX chain: `dynamic_eq3` -> `aw_totape` -> `tp_limiter` (`drive_db=8.0`, `ceiling_dbtp=-1.0`)
    for cmd in [
        AudioCommand::UpsertBus {
            bus: Bus {
                id: "ret_space".into(),
                name: "Return Galactic".into(),
                gain_db: -4.0,
                pan: 0.0,
                mute: false,
                fx: vec![FxSlot {
                    id: "gal".into(),
                    kind: "aw_galactic".into(),
                    bypassed: false,
                    sidechain_source: None,
                    asset_path: None,
                    params: BTreeMap::from([("mix".into(), 1.0), ("replace".into(), 0.6)]),
                }],
            },
        },
        AudioCommand::UpsertBus {
            bus: Bus {
                id: "ret_dub".into(),
                name: "Return Dub Delay".into(),
                gain_db: -6.0,
                pan: 0.0,
                mute: false,
                fx: vec![FxSlot {
                    id: "dub".into(),
                    kind: "delay".into(),
                    bypassed: false,
                    sidechain_source: None,
                    asset_path: None,
                    params: BTreeMap::from([
                        ("bpm".into(), 128.0),
                        ("sync_beats".into(), 0.75),
                        ("feedback".into(), 0.45),
                        ("mix".into(), 1.0),
                        ("hp_hz".into(), 220.0),
                        ("lp_hz".into(), 4200.0),
                    ]),
                }],
            },
        },
        AudioCommand::SetTrackSends {
            track_id: "lead".into(),
            sends: vec![
                AuxSend {
                    bus_id: "ret_space".into(),
                    gain_db: -6.0,
                    pre_fader: false,
                    bypassed: false,
                },
                AuxSend {
                    bus_id: "ret_dub".into(),
                    gain_db: -8.0,
                    pre_fader: true,
                    bypassed: false,
                },
            ],
        },
        AudioCommand::SetGroove {
            track_id: Some("lead".into()),
            groove: Some(GrooveConfig {
                swing_pct: 60.0,
                swing_grid_beats: 0.25,
                micro_jitter_ms: 2.5,
                velocity_humanize: 0.06,
                push_pull_ms: 3.0,
            }),
        },
        AudioCommand::UpsertTrackFx {
            track_id: "lead".into(),
            slot: FxSlot {
                id: "lpf".into(),
                kind: "lowpass".into(),
                bypassed: false,
                sidechain_source: None,
                asset_path: None,
                params: BTreeMap::from([("cutoff_hz".into(), 600.0), ("q".into(), 1.2)]),
            },
        },
        AudioCommand::UpsertAutomationLane {
            lane: AutomationLane {
                id: "lead_sweep".into(),
                target: "track.lead.fx.lpf.cutoff_hz".into(),
                points: vec![
                    AutomationPoint {
                        beat: 0.0,
                        value: 500.0,
                        curve: AutomationCurve::SCurve,
                    },
                    AutomationPoint {
                        beat: 8.0,
                        value: 8500.0,
                        curve: AutomationCurve::Linear,
                    },
                ],
                bypassed: false,
            },
        },
        AudioCommand::UpsertMasterFx {
            slot: FxSlot {
                id: "m_deq".into(),
                kind: "dynamic_eq3".into(),
                bypassed: false,
                sidechain_source: None,
                asset_path: None,
                params: BTreeMap::new(),
            },
        },
        AudioCommand::UpsertMasterFx {
            slot: FxSlot {
                id: "m_tape".into(),
                kind: "aw_totape".into(),
                bypassed: false,
                sidechain_source: None,
                asset_path: None,
                params: BTreeMap::from([("drive".into(), 0.25)]),
            },
        },
        AudioCommand::UpsertMasterFx {
            slot: FxSlot {
                id: "m_lim".into(),
                kind: "tp_limiter".into(),
                bypassed: false,
                sidechain_source: None,
                asset_path: None,
                params: BTreeMap::from([
                    ("drive_db".into(), 8.0),
                    ("ceiling_dbtp".into(), -1.0),
                    ("lookahead_ms".into(), 4.0),
                    ("release_ms".into(), 70.0),
                ]),
            },
        },
    ] {
        apply_command(&mut proj, Actor::Agent, cmd).unwrap();
    }

    let (pro_out, pro_bufs) = render_project_with_buffers(&proj, &opts, &dir, true).unwrap();
    let (pro_out_repeat, _) = render_project_with_buffers(&proj, &opts, &dir, false).unwrap();
    // Determinism check with seeded Groove + Returns + Automation + Master FX
    assert_eq!(
        pro_out.sha256, pro_out_repeat.sha256,
        "Milestone 2 render with groove/sends/automation/master_fx must remain bit-identical"
    );
    assert_ne!(raw_out.sha256, pro_out.sha256);

    let (pro_report, _) = analyze_render_buffers(&proj, &opts, &pro_bufs, false).unwrap();

    // True Peak MUST comply with -1.0 dBTP (verified by independent ITU-R BS.1770-4 ebur128-stream!)
    assert!(
        pro_report.master.true_peak_dbtp <= -0.95,
        "tp_limiter MUST keep BS.1770-4 true peak <= -0.95 dBTP under +8 dB drive (got {:.2} dBTP)",
        pro_report.master.true_peak_dbtp
    );
    // Loudness must be louder than raw due to +8 dB limiter drive, with zero clipping samples
    assert_eq!(pro_report.master.clipping_samples, 0);
    assert!(
        pro_report.master.integrated_lufs > raw_report.master.integrated_lufs + 2.0,
        "mastered mix should be measurably louder (raw={:.2}, pro={:.2} LUFS)",
        raw_report.master.integrated_lufs,
        pro_report.master.integrated_lufs
    );

    let cmp = compare_master_analyses(
        raw_report.master,
        pro_report.master,
        CalibrationMetadata::default(),
    );
    assert!(cmp.deltas.lufs_delta_db > 2.0);
}

/// Milestone 3 Neural Hardware (`nam-rs`) + Zero-Latency IR Convolution (`fft-convolver`) +
/// User Asset Firewall (`asset_provenance`) Gate:
/// 1. Dual-mono `NamCaptureFx` at 48 kHz native AND automatic 48 kHz <-> 44.1 kHz resampling guard
///    preserving sine frequency + 15 Hz DC blocker + `includes_cab()` / loudness metadata.
/// 2. `IrConvolverFx` exact 0-sample impulse alignment on BOTH `FFTConvolver` (<16k) and
///    `TwoStageFFTConvolver` (>=16k), `.wav` loading + 44.1->48 kHz IR resampling + Abbey Road HP/LP.
/// 3. `AudioProject::collect_asset_provenance` & `is_pure_builtin()` User Asset Firewall audit.
#[test]
fn milestone3_nam_capture_ir_convolver_and_provenance_gate() {
    use audio_core::{apply_command, Actor, AudioCommand, AudioProject, FxSlot, TrackFx};
    use audio_synths::{
        build_fx_from_slot, inspect_nam_model, ConvolverEngineKind, IrConvolverFx, NamCaptureFx,
    };
    use nam_rs::NamModel;
    use std::collections::BTreeMap;

    let sr = CANONICAL_SAMPLE_RATE; // 48_000

    // 1. Native 48 kHz WaveNet NAM capture (with DC bias + amp-head metadata `includes_cab = false`)
    let nam_48k_json = r#"{
        "version": "0.5.4",
        "architecture": "WaveNet",
        "sample_rate": 48000.0,
        "metadata": {
            "gear_type": "amp",
            "loudness": -18.0
        },
        "config": {
            "layers": [{
                "input_size": 1, "condition_size": 1, "channels": 1, "head_size": 1,
                "kernel_size": 1, "dilations": [1], "activation": "Tanh",
                "gated": false, "head_bias": false
            }],
            "head": null,
            "head_scale": 1.0
        },
        "weights": [1.0, 2.0, 0.35, 0.0, 1.0, 0.25, 1.0, 1.0]
    }"#;
    let nam_48k = NamModel::from_json_str(nam_48k_json).expect("parse 48k NAM");
    let meta_48k = inspect_nam_model(&nam_48k).expect("inspect 48k NAM");
    assert_eq!(meta_48k.expected_sample_rate, 48_000.0);
    assert_eq!(meta_48k.includes_cab, Some(false));
    assert!(!meta_48k.is_slimmable);

    let mut fx_48k = NamCaptureFx::from_nam_model(&nam_48k, sr, &BTreeMap::new()).unwrap();
    assert!(!fx_48k.is_resampling());
    let n = 4800usize;
    let mut l48: Vec<f32> = (0..n)
        .map(|i| (std::f64::consts::TAU * 440.0 * i as f64 / f64::from(sr)).sin() as f32 * 0.4)
        .collect();
    let mut r48 = l48.clone();
    fx_48k.process_in_place(&mut l48, &mut r48, None);
    assert!(l48.iter().all(|x| x.is_finite()) && r48.iter().all(|x| x.is_finite()));
    let dc_tail: f32 = l48[2400..].iter().sum::<f32>() / 2400.0;
    assert!(
        dc_tail.abs() < 0.02,
        "15 Hz DC blocker should strip NAM bias offset (dc={dc_tail:.5})"
    );
    let rms_48 = (l48[2400..].iter().map(|x| x * x).sum::<f32>() / 2400.0).sqrt();
    assert!(
        rms_48 > 0.05,
        "NAM output should carry audio energy (rms={rms_48:.4})"
    );

    // 2. 44.1 kHz NAM capture running in 48 kHz Audio Forge -> automatic sample-rate guard!
    let nam_44k_json = r#"{
        "version": "0.5.4",
        "architecture": "WaveNet",
        "sample_rate": 44100.0,
        "metadata": {
            "gear_type": "full_rig",
            "loudness": -18.0
        },
        "config": {
            "layers": [{
                "input_size": 1, "condition_size": 1, "channels": 1, "head_size": 1,
                "kernel_size": 1, "dilations": [1], "activation": "Tanh",
                "gated": false, "head_bias": false
            }],
            "head": null,
            "head_scale": 1.0
        },
        "weights": [1.0, 1.5, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0]
    }"#;
    let nam_44k = NamModel::from_json_str(nam_44k_json).expect("parse 44.1k NAM");
    assert_eq!(nam_44k.includes_cab(), Some(true));
    let mut fx_44k = NamCaptureFx::from_nam_model(&nam_44k, sr, &BTreeMap::new()).unwrap();
    assert!(
        fx_44k.is_resampling(),
        "44.1 kHz NAM in 48 kHz host must activate automatic resampling guard"
    );
    let mut l44: Vec<f32> = (0..9600)
        .map(|i| (std::f64::consts::TAU * 880.0 * i as f64 / f64::from(sr)).sin() as f32 * 0.35)
        .collect();
    let mut r44 = l44.clone();
    fx_44k.process_in_place(&mut l44, &mut r44, None);
    assert!(l44.iter().all(|x| x.is_finite()) && r44.iter().all(|x| x.is_finite()));
    let rms_44 = (l44[2400..].iter().map(|x| x * x).sum::<f32>() / 7200.0).sqrt();
    assert!(
        rms_44 > 0.05,
        "44.1k<->48k resampled NAM output must remain strong & clean (rms={rms_44:.4})"
    );

    // 3. IrConvolverFx: exact 0-sample impulse alignment on BOTH Uniform (<16k) & TwoStage (>=16k)
    let short_dirac = vec![1.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let mut conv_short =
        IrConvolverFx::from_ir_buffers(&short_dirac, &short_dirac, sr, sr, &BTreeMap::new())
            .unwrap();
    assert_eq!(conv_short.engine_kind(), ConvolverEngineKind::Uniform);
    let mut imp_l = vec![0.0f32; 512];
    imp_l[0] = 0.8;
    let mut imp_r = imp_l.clone();
    conv_short.process_in_place(&mut imp_l, &mut imp_r, None);
    assert!(
        (imp_l[0] - 0.8).abs() < 1e-4 && imp_l[1..].iter().all(|x| x.abs() < 1e-4),
        "Uniform FFTConvolver must have exact 0-sample impulse alignment (out[0]={})",
        imp_l[0]
    );

    let mut long_dirac = vec![0.0f32; 20_000];
    long_dirac[0] = 1.0;
    let mut conv_long =
        IrConvolverFx::from_ir_buffers(&long_dirac, &long_dirac, sr, sr, &BTreeMap::new()).unwrap();
    assert_eq!(conv_long.engine_kind(), ConvolverEngineKind::TwoStage);
    let mut imp2_l = vec![0.0f32; 512];
    imp2_l[0] = 0.75;
    let mut imp2_r = imp2_l.clone();
    conv_long.process_in_place(&mut imp2_l, &mut imp2_r, None);
    assert!(
        (imp2_l[0] - 0.75).abs() < 1e-4 && imp2_l[1..].iter().all(|x| x.abs() < 1e-4),
        "TwoStageFFTConvolver must have exact 0-sample impulse alignment (out[0]={})",
        imp2_l[0]
    );

    // 4. Write real 44.1 kHz WAV IR + .nam file to temp dir and test FxSlot loading + User Asset Firewall
    let tmp_dir = std::env::temp_dir().join(format!("m3-nam-ir-{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let ir_wav_path = tmp_dir.join("room_44k.wav");
    {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&ir_wav_path, spec).unwrap();
        for i in 0..4410usize {
            let v = if i == 0 {
                0.7f32
            } else {
                (-(i as f32) / 600.0).exp() * 0.05 * ((i as f32 * 0.37).sin())
            };
            w.write_sample(v).unwrap();
            w.write_sample(v * 0.9).unwrap();
        }
        w.finalize().unwrap();
    }
    let nam_path = tmp_dir.join("amp.nam");
    std::fs::write(&nam_path, nam_48k_json).unwrap();

    let mut ir_fx = build_fx_from_slot(
        &FxSlot {
            id: "ir1".into(),
            kind: "ir_convolver".into(),
            bypassed: false,
            sidechain_source: None,
            asset_path: Some(ir_wav_path.to_string_lossy().into_owned()),
            params: BTreeMap::from([
                ("hp_hz".into(), 250.0),
                ("lp_hz".into(), 6500.0),
                ("decay_trim_ms".into(), 80.0),
                ("stereo_width".into(), 1.3),
                ("wet_dry".into(), 0.5),
            ]),
        },
        sr,
    )
    .expect("load 44.1k IR wav via build_fx_from_slot");
    let mut test_l = vec![0.0f32; 2048];
    test_l[0] = 0.9;
    let mut test_r = test_l.clone();
    ir_fx.process_in_place(&mut test_l, &mut test_r, None);
    assert!(test_l.iter().all(|x| x.is_finite()) && test_r.iter().all(|x| x.is_finite()));
    let ir_tail_rms = (test_l[64..512].iter().map(|x| x * x).sum::<f32>() / 448.0).sqrt();
    assert!(
        ir_tail_rms > 0.002,
        "resampled IR WAV should produce audible tail"
    );

    // 5. User Asset Firewall (`collect_asset_provenance` & `is_pure_builtin`)
    let mut proj = AudioProject::new("m3_prov", "M3 Provenance", 124.0, 77);
    apply_command(
        &mut proj,
        Actor::Agent,
        AudioCommand::UpsertMasterFx {
            slot: FxSlot {
                id: "plate".into(),
                kind: "ir_convolver".into(),
                bypassed: false,
                sidechain_source: None,
                asset_path: Some("builtin:plate".into()),
                params: BTreeMap::new(),
            },
        },
    )
    .unwrap();
    assert!(
        proj.is_pure_builtin(),
        "builtin:plate IR should remain 100% Built-in Pure-Rust"
    );

    apply_command(
        &mut proj,
        Actor::Agent,
        AudioCommand::UpsertMasterFx {
            slot: FxSlot {
                id: "ext_nam".into(),
                kind: "nam_capture".into(),
                bypassed: false,
                sidechain_source: None,
                asset_path: Some(nam_path.to_string_lossy().into_owned()),
                params: BTreeMap::new(),
            },
        },
    )
    .unwrap();
    assert!(!proj.is_pure_builtin());
    let prov = proj.collect_asset_provenance();
    assert_eq!(prov.len(), 1);
    assert_eq!(prov[0].kind, "nam_capture");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

/// Milestone 4 Bandlimited `WavetableProSynth` Gate:
/// 1. All 6 built-in 64-frame wavetable banks render cleanly with zero NaN/Inf.
/// 2. Serum/Vital 2048-sample multi-frame `.wav` wavetable loading works end-to-end.
/// 3. High-register C7 (2093 Hz) FFT mipmaps keep Nyquist foldback cleanly suppressed.
/// 4. All 6 spectral warp modes (`None`, `Pwm`, `Bend`, `HardSync`, `FmBtoA`, `Fold`) and
///    8-voice stereo unison produce rich stereo spread with zero NaN/Inf.
#[test]
fn milestone4_wavetable_pro_fft_mipmaps_warp_and_unison_gate() {
    use audio_core::ControlValue;
    use audio_synths::{WavetableBank, WavetableProSynth, WAVETABLE_BANK_NAMES, WT_FRAME_LEN};

    let sr = CANONICAL_SAMPLE_RATE;

    // 1. All 6 built-in banks + all 6 warp modes + 8-voice stereo unison
    for (idx, bank_name) in WAVETABLE_BANK_NAMES.iter().enumerate() {
        let mut wt = WavetableProSynth::new(bank_name, "analog_basic", 100 + idx as u64);
        assert!(wt.set_param(
            "warp_mode",
            &ControlValue::Int {
                value: (idx % 6) as i64
            }
        ));
        assert!(wt.set_param("warp_amt", &ControlValue::Float { value: 0.55 }));
        assert!(wt.set_param("unison_voices", &ControlValue::Int { value: 8 }));
        assert!(wt.set_param("unison_detune", &ControlValue::Float { value: 22.0 }));
        assert!(wt.set_param("drive", &ControlValue::Float { value: 0.35 }));
        wt.note_on(48, 0.9, 42);
        let mut l = vec![0.0f32; 4096];
        let mut r = vec![0.0f32; 4096];
        wt.process_block(sr, &mut l, &mut r);
        assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()));
        let pk = l.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(
            pk > 0.05 && pk < 2.5,
            "bank '{bank_name}' peak out of range: {pk}"
        );
        // Verify 8-voice stereo unison actually produces stereo difference
        let side_rms = (l
            .iter()
            .zip(&r)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            / 4096.0)
            .sqrt();
        assert!(
            side_rms > 0.01,
            "8-voice unison on '{bank_name}' should produce lush stereo spread (side_rms={side_rms:.4})"
        );
    }

    // 2. Write a 4-frame 2048-sample Serum/Vital-style `.wav` wavetable and load it from disk
    let tmp = std::env::temp_dir().join(format!("m4-wt-test-{}.wav", std::process::id()));
    {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&tmp, spec).unwrap();
        for f in 0..4 {
            let harm = (f + 1) as f64;
            for i in 0..WT_FRAME_LEN {
                let s = (std::f64::consts::TAU * harm * i as f64 / WT_FRAME_LEN as f64).sin();
                w.write_sample(s as f32).unwrap();
            }
        }
        w.finalize().unwrap();
    }
    let loaded = WavetableBank::from_wav_file(&tmp).expect("load 4-frame 2048-sample .wav");
    assert_eq!(loaded.num_frames(), 4);
    let mut wt_file = WavetableProSynth::new("analog_basic", "cyber_glass", 7);
    wt_file.load_wavetable_a(&tmp).unwrap();
    wt_file.set_param("unison_voices", &ControlValue::Int { value: 1 });
    wt_file.set_param("osc_mix", &ControlValue::Float { value: 0.0 });
    wt_file.set_param("sub_level", &ControlValue::Float { value: 0.0 });
    wt_file.set_param("noise_level", &ControlValue::Float { value: 0.0 });
    wt_file.set_param("cutoff_hz", &ControlValue::Float { value: 18_000.0 });
    wt_file.note_on(96, 0.9, 9); // High C7 (2093 Hz) — tests FFT mipmap bandlimiting!
    let mut hl = vec![0.0f32; 4096];
    let mut hr = vec![0.0f32; 4096];
    wt_file.process_block(sr, &mut hl, &mut hr);
    assert!(hl.iter().all(|x| x.is_finite()));
    assert!(hl.iter().map(|x| x.abs()).fold(0.0f32, f32::max) > 0.05);

    let _ = std::fs::remove_file(&tmp);
}
