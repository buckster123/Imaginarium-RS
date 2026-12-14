//! Deterministic 48 kHz stereo offline rendering engine (`BLOCK_SIZE = 256`).
//!
//! Renders an `AudioProject` over `[start_beat, end_beat)` into bit-identical
//! 24-bit stereo WAV bytes, optional per-track stem WAVs, SHA-256 digest, and a
//! `LiveTelemetryFrame` summary.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::Context;
use sha2::{Digest, Sha256};

use crate::rng::{derive_event_seed, SeededRng};
use crate::sampler::{db_to_lin, equal_power_pan, load_wav_48k, BasicSynth, SamplerSynth};
use crate::synth::{ControlValue, UniversalSynth};
use crate::telemetry::LiveTelemetryFrame;
use crate::types::{AudioProject, SoundSource, Track, BLOCK_SIZE, CANONICAL_SAMPLE_RATE};

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub start_beat: f64,
    pub end_beat: f64,
    pub render_stems: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            start_beat: 0.0,
            end_beat: 16.0, // 4 bars in 4/4
            render_stems: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderOutput {
    pub master_wav: Vec<u8>,
    pub stems_wav: BTreeMap<String, Vec<u8>>,
    pub sha256: String,
    pub duration_s: f64,
    pub sample_rate: u32,
    pub total_frames: usize,
    pub telemetry: LiveTelemetryFrame,
}

/// Raw stereo `f32` PCM buffers retained alongside a `RenderOutput` for zero-decode
/// downstream MIR analysis (`audio-analyze`).
#[derive(Debug, Clone)]
pub struct RenderBuffers {
    pub sample_rate: u32,
    pub master_l: Vec<f32>,
    pub master_r: Vec<f32>,
    pub stems_pcm: BTreeMap<String, (Vec<f32>, Vec<f32>)>,
}

#[derive(Debug, Clone)]
enum ScheduledEvent {
    NoteOn {
        sample: usize,
        note: u8,
        midi_pitch: f64,
        velocity: f32,
        seed: u64,
    },
    NoteOff {
        sample: usize,
        note: u8,
    },
    Param {
        sample: usize,
        param_id: String,
        value: f64,
    },
}

impl ScheduledEvent {
    fn sample(&self) -> usize {
        match self {
            Self::NoteOn { sample, .. }
            | Self::NoteOff { sample, .. }
            | Self::Param { sample, .. } => *sample,
        }
    }
}

/// Convert a musical beat position to seconds using the project's stepwise `bpm_map`.
pub fn beat_to_seconds(project: &AudioProject, beat: f64) -> f64 {
    if beat <= 0.0 {
        return 0.0;
    }
    let mut pts = project.bpm_map.clone();
    pts.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    if pts.is_empty() || pts[0].beat > 0.0 {
        pts.insert(
            0,
            crate::types::TempoPoint {
                beat: 0.0,
                bpm: 128.0,
            },
        );
    }
    let mut sec = 0.0;
    for i in 0..pts.len() {
        let seg_start = pts[i].beat;
        if seg_start >= beat {
            break;
        }
        let seg_end = pts.get(i + 1).map(|p| p.beat.min(beat)).unwrap_or(beat);
        let bpm = pts[i].bpm.clamp(30.0, 300.0);
        sec += (seg_end - seg_start).max(0.0) * (60.0 / bpm);
    }
    sec
}

/// Render an `AudioProject` offline into deterministic 48 kHz stereo 24-bit WAV bytes.
pub fn render_project(
    project: &AudioProject,
    opts: &RenderOptions,
    project_dir: &Path,
) -> anyhow::Result<RenderOutput> {
    let (out, _) = render_project_with_buffers(project, opts, project_dir, false)?;
    Ok(out)
}

/// Render an `AudioProject` offline and also return the exact stereo `f32` PCM buffers
/// for master (and optionally every active track stem) so `audio-analyze` can run MIR
/// directly with zero encode/decode overhead.
pub fn render_project_with_buffers(
    project: &AudioProject,
    opts: &RenderOptions,
    project_dir: &Path,
    capture_stems_pcm: bool,
) -> anyhow::Result<(RenderOutput, RenderBuffers)> {
    if !opts.start_beat.is_finite()
        || !opts.end_beat.is_finite()
        || opts.end_beat <= opts.start_beat
    {
        anyhow::bail!(
            "invalid render beat range [{}, {})",
            opts.start_beat,
            opts.end_beat
        );
    }

    let sr = CANONICAL_SAMPLE_RATE;
    let t_start = beat_to_seconds(project, opts.start_beat);
    let t_end = beat_to_seconds(project, opts.end_beat);
    let duration_s = (t_end - t_start).max(0.05);
    let total_frames = (duration_s * f64::from(sr)).round() as usize;

    let any_solo = project.tracks.values().any(|t| t.solo);

    let mut master_l = vec![0.0f32; total_frames];
    let mut master_r = vec![0.0f32; total_frames];
    let mut bus_bufs: BTreeMap<String, (Vec<f32>, Vec<f32>)> = BTreeMap::new();
    let mut stems_wav: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut stems_pcm: BTreeMap<String, (Vec<f32>, Vec<f32>)> = BTreeMap::new();
    let mut track_envelopes: BTreeMap<String, f32> = BTreeMap::new();
    let mut synth_probes: BTreeMap<String, Vec<f32>> = BTreeMap::new();

    // Two-pass topological ordering: render sidechain key source tracks FIRST so
    // downstream tracks with `fx.sidechain_source` OR `NativeSynth { preset: "repulsor:<tid>" | "exciter:<tid>" }`
    // receive exact latency-aligned cross-track audio!
    let mut sc_keys: std::collections::BTreeSet<String> = project
        .tracks
        .values()
        .flat_map(|t| t.fx.iter().filter_map(|f| f.sidechain_source.clone()))
        .collect();
    let mut synth_sc_source: BTreeMap<String, String> = BTreeMap::new();
    for (tid, track) in &project.tracks {
        if let SoundSource::NativeSynth {
            preset: Some(p), ..
        } = &track.source
        {
            if let Some(key_tid) = p
                .strip_prefix("repulsor:")
                .or_else(|| p.strip_prefix("exciter:"))
            {
                let key = key_tid.trim();
                if !key.is_empty() && key != tid && project.tracks.contains_key(key) {
                    sc_keys.insert(key.to_string());
                    synth_sc_source.insert(tid.clone(), key.to_string());
                }
            }
        }
    }
    let mut ordered_tids: Vec<String> = Vec::with_capacity(project.tracks.len());
    for tid in project.tracks.keys() {
        if sc_keys.contains(tid) {
            ordered_tids.push(tid.clone());
        }
    }
    for tid in project.tracks.keys() {
        if !sc_keys.contains(tid) {
            ordered_tids.push(tid.clone());
        }
    }
    let mut sidechain_cache: BTreeMap<String, (Vec<f32>, Vec<f32>)> = BTreeMap::new();

    for tid in &ordered_tids {
        let track = &project.tracks[tid];
        if track.mute || (any_solo && !track.solo) {
            track_envelopes.insert(tid.clone(), 0.0);
            continue;
        }
        let mut synth = build_track_synth(project, track, project_dir)?;
        let events =
            schedule_track_events(project, track, opts.start_beat, opts.end_beat, t_start, sr);

        let mut tr_l = vec![0.0f32; total_frames];
        let mut tr_r = vec![0.0f32; total_frames];
        let mut blk_l = [0.0f32; BLOCK_SIZE];
        let mut blk_r = [0.0f32; BLOCK_SIZE];

        let mut ev_idx = 0usize;
        let mut pos = 0usize;

        let tr_gain = db_to_lin(track.gain_db);
        let (pan_l, pan_r) = equal_power_pan(track.pan);

        let synth_sc_key = synth_sc_source.get(tid).cloned();

        while pos < total_frames {
            let block_len = BLOCK_SIZE.min(total_frames - pos);
            let block_end = pos + block_len;
            blk_l[..block_len].fill(0.0);
            blk_r[..block_len].fill(0.0);

            if let Some(ref key_id) = synth_sc_key {
                if let Some((sc_l, sc_r)) = sidechain_cache.get(key_id) {
                    if block_end <= sc_l.len() && block_end <= sc_r.len() {
                        synth.feed_sidechain_block(
                            sr,
                            &sc_l[pos..block_end],
                            &sc_r[pos..block_end],
                        );
                    }
                }
            }

            // Process sub-blocks accurately at event boundaries inside the 256-sample block.
            let mut sub_start = 0usize;
            while ev_idx < events.len() && events[ev_idx].sample() < block_end {
                let ev_offset = events[ev_idx].sample().saturating_sub(pos).min(block_len);
                if ev_offset > sub_start {
                    synth.process_block(
                        sr,
                        &mut blk_l[sub_start..ev_offset],
                        &mut blk_r[sub_start..ev_offset],
                    );
                    sub_start = ev_offset;
                }
                match &events[ev_idx] {
                    ScheduledEvent::NoteOn {
                        note,
                        midi_pitch,
                        velocity,
                        seed,
                        ..
                    } => {
                        if (*midi_pitch - f64::from(*note)).abs() > 1e-6 {
                            synth.note_on_microtonal(*note, *midi_pitch, *velocity, *seed);
                        } else {
                            synth.note_on(*note, *velocity, *seed);
                        }
                    }
                    ScheduledEvent::NoteOff { note, .. } => synth.note_off(*note),
                    ScheduledEvent::Param {
                        param_id, value, ..
                    } => {
                        let _ = synth.set_param(param_id, &ControlValue::Float { value: *value });
                    }
                }
                ev_idx += 1;
            }
            if sub_start < block_len {
                synth.process_block(
                    sr,
                    &mut blk_l[sub_start..block_len],
                    &mut blk_r[sub_start..block_len],
                );
            }

            for k in 0..block_len {
                tr_l[pos + k] = sanitize_sample(blk_l[k]) * tr_gain * pan_l;
                tr_r[pos + k] = sanitize_sample(blk_r[k]) * tr_gain * pan_r;
            }
            pos = block_end;
        }

        // Run track FX chain (supporting both retrocausal full-timeline Chrono-Fold & forward FX!)
        if let Some(factory) = crate::synth::plugin_factory() {
            for slot in &track.fx {
                if slot.bypassed {
                    continue;
                }
                if let Some(mut fx) = factory.build_fx(slot, sr) {
                    let sc = slot
                        .sidechain_source
                        .as_deref()
                        .and_then(|key_id| sidechain_cache.get(key_id))
                        .map(|(sl, sr_b)| (sl.as_slice(), sr_b.as_slice()));
                    if !fx.process_offline_full(&mut tr_l, &mut tr_r, sc) {
                        fx.process_in_place(&mut tr_l, &mut tr_r, sc);
                    }
                }
            }
        }

        let mut rms_acc = 0.0f64;
        for i in 0..total_frames {
            let sl = sanitize_sample(tr_l[i]);
            let sr_s = sanitize_sample(tr_r[i]);
            tr_l[i] = sl;
            tr_r[i] = sr_s;
            rms_acc += f64::from(sl * sl + sr_s * sr_s) * 0.5;
        }
        let rms = (rms_acc / total_frames.max(1) as f64).sqrt() as f32;
        track_envelopes.insert(tid.clone(), (rms * 4.0).clamp(0.0, 1.0));
        for probe in &synth.manifest().probes {
            if let Some(p) = synth.read_probe(&probe.id) {
                synth_probes.insert(format!("{tid}.{}", probe.id), p);
            }
        }

        if sc_keys.contains(tid) {
            sidechain_cache.insert(tid.clone(), (tr_l.clone(), tr_r.clone()));
        }

        if opts.render_stems {
            stems_wav.insert(tid.clone(), encode_wav_24bit(&tr_l, &tr_r, sr)?);
        }

        // Route into bus (if configured and present) or directly into master.
        if let Some(bid) = &track.bus_id {
            if project.buses.contains_key(bid) {
                let entry = bus_bufs
                    .entry(bid.clone())
                    .or_insert_with(|| (vec![0.0; total_frames], vec![0.0; total_frames]));
                for i in 0..total_frames {
                    entry.0[i] += tr_l[i];
                    entry.1[i] += tr_r[i];
                }
                if capture_stems_pcm {
                    stems_pcm.insert(tid.clone(), (tr_l, tr_r));
                }
                continue;
            }
        }
        for i in 0..total_frames {
            master_l[i] += tr_l[i];
            master_r[i] += tr_r[i];
        }
        if capture_stems_pcm {
            stems_pcm.insert(tid.clone(), (tr_l, tr_r));
        }
    }

    // Sum buses into master (applying bus FX chains if any)
    for (bid, (mut bl, mut br)) in bus_bufs {
        if let Some(bus) = project.buses.get(&bid) {
            if bus.mute {
                continue;
            }
            if let Some(factory) = crate::synth::plugin_factory() {
                for slot in &bus.fx {
                    if slot.bypassed {
                        continue;
                    }
                    if let Some(mut fx) = factory.build_fx(slot, sr) {
                        let sc = slot
                            .sidechain_source
                            .as_deref()
                            .and_then(|key_id| sidechain_cache.get(key_id))
                            .map(|(sl, sr_b)| (sl.as_slice(), sr_b.as_slice()));
                        if !fx.process_offline_full(&mut bl, &mut br, sc) {
                            fx.process_in_place(&mut bl, &mut br, sc);
                        }
                    }
                }
            }
            let bg = db_to_lin(bus.gain_db);
            let (pl, pr) = equal_power_pan(bus.pan);
            for i in 0..total_frames {
                master_l[i] += bl[i] * bg * pl;
                master_r[i] += br[i] * bg * pr;
            }
        }
    }

    // Master gain + smooth safety soft-clipper (zero NaN/Inf, ceiling <= -0.1 dBFS)
    let mg = db_to_lin(project.master_gain_db);
    let mut peak_l = 0.0f32;
    let mut peak_r = 0.0f32;
    for i in 0..total_frames {
        let l = soft_limit(sanitize_sample(master_l[i] * mg));
        let r = soft_limit(sanitize_sample(master_r[i] * mg));
        master_l[i] = l;
        master_r[i] = r;
        peak_l = peak_l.max(l.abs());
        peak_r = peak_r.max(r.abs());
    }

    let master_wav = encode_wav_24bit(&master_l, &master_r, sr)?;
    let mut hasher = Sha256::new();
    hasher.update(&master_wav);
    let sha256 = hex::encode(hasher.finalize());

    let telemetry = LiveTelemetryFrame {
        project_id: project.id.clone(),
        beat_pos: opts.end_beat,
        bpm: project.bpm_at(opts.start_beat),
        master_peak_db: [lin_to_db(peak_l), lin_to_db(peak_r)],
        master_bands_7: [0.0; 7], // Populated by Phase 2 audio-analyze FFT bridge
        track_envelopes,
        synth_probes,
        lookahead: None,
    };

    let out = RenderOutput {
        master_wav,
        stems_wav,
        sha256,
        duration_s,
        sample_rate: sr,
        total_frames,
        telemetry,
    };
    let buffers = RenderBuffers {
        sample_rate: sr,
        master_l,
        master_r,
        stems_pcm,
    };
    Ok((out, buffers))
}

/// Instantiate a track's canonical `UniversalSynth` for rendering or sub-50ms patch audition.
pub fn build_track_synth(
    project: &AudioProject,
    track: &Track,
    project_dir: &Path,
) -> anyhow::Result<Box<dyn UniversalSynth>> {
    match &track.source {
        SoundSource::BasicSynth {
            waveform,
            adsr,
            cutoff,
            ..
        } => Ok(Box::new(BasicSynth::new(*waveform, adsr.clone(), *cutoff))),
        SoundSource::Sampler {
            sample_id,
            root_note,
            mode,
            adsr,
        } => {
            let asset = project
                .sample_vault
                .get(sample_id)
                .ok_or_else(|| anyhow::anyhow!("sample '{sample_id}' missing from sample_vault"))?;
            let path = resolve_sample_path(&asset.file_path, project_dir);
            let loaded = load_wav_48k(&path)?;
            Ok(Box::new(SamplerSynth::new_chromatic(
                loaded,
                *root_note,
                mode.clone(),
                adsr.clone(),
            )))
        }
        SoundSource::SlicedKit { sample_id, slices } => {
            let asset = project
                .sample_vault
                .get(sample_id)
                .ok_or_else(|| anyhow::anyhow!("sample '{sample_id}' missing from sample_vault"))?;
            let path = resolve_sample_path(&asset.file_path, project_dir);
            let loaded = load_wav_48k(&path)?;
            Ok(Box::new(SamplerSynth::new_sliced_kit(
                loaded,
                slices.clone(),
            )))
        }
        SoundSource::NativeSynth { .. }
        | SoundSource::LiveDsp { .. }
        | SoundSource::SoundFont { .. }
        | SoundSource::ClapPlugin { .. } => {
            if let Some(factory) = crate::synth::plugin_factory() {
                if let Some(res) = factory.build_synth(project, track, project_dir) {
                    return res;
                }
            }
            anyhow::bail!(
                "synth/CLAP plugin factory not registered (call audio_forge::open_forge_store() or register_plugin_factory())"
            )
        }
    }
}

fn resolve_sample_path(raw: &str, project_dir: &Path) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        project_dir.join(p)
    }
}

fn schedule_track_events(
    project: &AudioProject,
    track: &Track,
    start_beat: f64,
    end_beat: f64,
    t_start: f64,
    sr: u32,
) -> Vec<ScheduledEvent> {
    let mut events = Vec::new();
    let beats_per_bar = f64::from(project.time_sig.0.max(1));
    let inst_prefix = format!("track.{}.inst.", track.id);

    for clip in &track.clips {
        let Some(pat) = project.patterns.get(&clip.pattern_id) else {
            continue;
        };
        let pat_len = pat.length_beats.max(0.25);
        for rep in 0..clip.repeats.max(1) {
            let clip_offset = clip.start_beat + f64::from(rep) * pat_len;
            if clip_offset >= end_beat || clip_offset + pat_len <= start_beat {
                continue;
            }

            for (ev_i, ev) in pat.events.iter().enumerate() {
                let abs_beat = clip_offset + ev.beat;
                if abs_beat < start_beat - 1e-9 || abs_beat >= end_beat {
                    continue;
                }
                let bar_idx = (abs_beat / beats_per_bar).floor().max(0.0) as u64;
                let seed = derive_event_seed(
                    project.project_seed,
                    bar_idx,
                    &track.id,
                    (rep as u64) * 10_000 + ev_i as u64,
                );
                let mut rng = SeededRng::new(seed);
                if ev.probability < 1.0 && rng.next_f32() > ev.probability {
                    continue;
                }

                let ratchet = ev.ratchet.clamp(1, 8);
                let sub_dur = ev.duration_beats.max(0.03) / f64::from(ratchet);
                for r in 0..ratchet {
                    let sub_beat = abs_beat + f64::from(r) * sub_dur;
                    if sub_beat >= end_beat {
                        break;
                    }
                    let on_t = (beat_to_seconds(project, sub_beat) - t_start).max(0.0);
                    let off_t =
                        (beat_to_seconds(project, sub_beat + sub_dur * 0.92) - t_start).max(on_t);
                    let on_sample = (on_t * f64::from(sr)).round() as usize;
                    let off_sample = (off_t * f64::from(sr)).round() as usize;
                    let sub_seed = derive_event_seed(
                        project.project_seed,
                        bar_idx,
                        &track.id,
                        seed.wrapping_add(u64::from(r)),
                    );
                    events.push(ScheduledEvent::NoteOn {
                        sample: on_sample,
                        note: ev.note,
                        midi_pitch: f64::from(ev.note),
                        velocity: ev.velocity.clamp(0.0, 1.0),
                        seed: sub_seed,
                    });
                    events.push(ScheduledEvent::NoteOff {
                        sample: off_sample.max(on_sample + 1),
                        note: ev.note,
                    });
                }
            }

            // Schedule pattern-local instrument automation lanes
            for (target, pts) in &pat.automation {
                if let Some(param_id) = target.strip_prefix(&inst_prefix) {
                    for pt in pts {
                        let abs_beat = clip_offset + pt.beat;
                        if abs_beat < start_beat - 1e-9 || abs_beat >= end_beat {
                            continue;
                        }
                        let t = (beat_to_seconds(project, abs_beat) - t_start).max(0.0);
                        events.push(ScheduledEvent::Param {
                            sample: (t * f64::from(sr)).round() as usize,
                            param_id: param_id.to_string(),
                            value: pt.value,
                        });
                    }
                }
            }
        }
    }

    events.sort_by_key(|e| e.sample());

    // Phase 7 Ratio-Gravity: solve microtonal spring-physics chords & BPM-locked acoustic beating!
    if let Some(cfg) = project.tuning.as_ref().filter(|t| t.enabled) {
        let is_drum_track = matches!(
            &track.source,
            SoundSource::NativeSynth { model_id, .. } if model_id.eq_ignore_ascii_case("circuit_drums")
        ) || cfg.exclude_tracks.iter().any(|x| x == &track.id);

        if !is_drum_track {
            let bpm = project.bpm_at(start_beat);
            let note_indices: Vec<usize> = events
                .iter()
                .enumerate()
                .filter_map(|(idx, e)| matches!(e, ScheduledEvent::NoteOn { .. }).then_some(idx))
                .collect();

            let mut k = 0usize;
            while k < note_indices.len() {
                let first_samp = events[note_indices[k]].sample();
                let mut cluster = vec![note_indices[k]];
                let mut j = k + 1;
                while j < note_indices.len()
                    && events[note_indices[j]].sample().saturating_sub(first_samp) <= 512
                {
                    cluster.push(note_indices[j]);
                    j += 1;
                }
                if cluster.len() >= 2 {
                    let notes: Vec<u8> = cluster
                        .iter()
                        .filter_map(|&idx| match events[idx] {
                            ScheduledEvent::NoteOn { note, .. } => Some(note),
                            _ => None,
                        })
                        .collect();
                    let sol = crate::tuning::solve_ratio_gravity_chord(&notes, bpm, cfg);
                    for (ci, &ev_idx) in cluster.iter().enumerate() {
                        if let ScheduledEvent::NoteOn { midi_pitch, .. } = &mut events[ev_idx] {
                            if let Some(v) = sol.voices.get(ci) {
                                *midi_pitch = v.solved_midi;
                            }
                        }
                    }
                }
                k = j;
            }
        }
    }

    events
}

#[inline]
fn sanitize_sample(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

/// Smooth soft-clip safety limiter keeping peak cleanly below 0 dBFS (`<= 0.985`).
#[inline]
fn soft_limit(x: f32) -> f32 {
    if x.abs() <= 0.85 {
        x
    } else {
        let sign = x.signum();
        let excess = x.abs() - 0.85;
        sign * (0.85 + 0.135 * (excess / 0.135).tanh())
    }
}

#[inline]
fn lin_to_db(x: f32) -> f32 {
    if x <= 1e-6 {
        -96.0
    } else {
        (20.0 * x.log10() * 100.0).round() / 100.0
    }
}

/// Encode stereo `f32` buffers into 24-bit stereo PCM WAV bytes via `hound`.
pub fn encode_wav_24bit(left: &[f32], right: &[f32], sample_rate: u32) -> anyhow::Result<Vec<u8>> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cursor = Cursor::new(Vec::with_capacity(left.len() * 6 + 64));
    {
        let mut writer =
            hound::WavWriter::new(&mut cursor, spec).context("create 24-bit WAV writer")?;
        let scale = ((1i32 << 23) - 1) as f32;
        for (&l, &r) in left.iter().zip(right.iter()) {
            let il = (sanitize_sample(l).clamp(-1.0, 1.0) * scale).round() as i32;
            let ir = (sanitize_sample(r).clamp(-1.0, 1.0) * scale).round() as i32;
            writer.write_sample(il)?;
            writer.write_sample(ir)?;
        }
        writer.finalize()?;
    }
    Ok(cursor.into_inner())
}
