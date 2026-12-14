//! Pure-DSP pitch detection & vocal/hum-to-MIDI quantization powered by `pitch-core`
//! (`SwipeEstimator` / `PraatAcEstimator` — MIT OR Apache-2.0, zero LGPL weights).

use audio_core::{NoteEvent, Pattern};
use pitch_core::{PitchFrame, PitchTracker, PraatAcEstimator, SwipeEstimator};

use crate::types::{
    hz_to_midi, midi_to_note_name, HumToMidiOptions, HumToMidiResult, SampleBuffer,
};

/// Run pure-DSP streaming f0 estimation over a 48 kHz `SampleBuffer`.
/// Uses `SwipeEstimator` (fast, robust harmonic comb) with `PraatAcEstimator` fallback.
pub fn detect_pitch_contour(buf: &SampleBuffer) -> Vec<PitchFrame> {
    if buf.len_frames() < 512 {
        return Vec::new();
    }
    let mono = buf.to_mono();
    let sr = buf.sample_rate;

    if let Ok(est) = SwipeEstimator::new() {
        if let Ok(frames) = run_tracker(Box::new(est), sr, &mono) {
            if frames
                .iter()
                .any(|f| f.confidence > 0.2 && f.pitch_hz > 30.0)
            {
                return frames;
            }
        }
    }
    if let Ok(est) = PraatAcEstimator::new(true) {
        if let Ok(frames) = run_tracker(Box::new(est), sr, &mono) {
            return frames;
        }
    }
    Vec::new()
}

fn run_tracker(
    est: Box<dyn pitch_core::PitchEstimator>,
    sr: u32,
    mono: &[f32],
) -> pitch_core::Result<Vec<PitchFrame>> {
    let mut tracker = PitchTracker::from_boxed(est, sr, 1024)?;
    let mut out = Vec::new();
    // Feed in 2048-sample chunks + small trailing silence pad so final frames flush cleanly
    let chunk_size = 2048;
    for chunk in mono.chunks(chunk_size) {
        out.extend(tracker.process(chunk)?);
    }
    let pad = vec![0.0f32; 2048];
    out.extend(tracker.process(&pad)?);
    Ok(out)
}

/// Compute confidence-weighted median fundamental frequency and nearest MIDI root note.
pub fn estimate_root_pitch(contour: &[PitchFrame]) -> Option<(f32, u8)> {
    let mut voiced: Vec<(f32, f32)> = contour
        .iter()
        .filter(|f| f.confidence >= 0.25 && f.pitch_hz >= 40.0 && f.pitch_hz <= 2_400.0)
        .map(|f| (f.pitch_hz, f.confidence))
        .collect();
    if voiced.is_empty() {
        return None;
    }
    voiced.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total_w: f32 = voiced.iter().map(|v| v.1).sum();
    let mut acc = 0.0f32;
    let mut med_hz = voiced[voiced.len() / 2].0;
    for &(hz, w) in &voiced {
        acc += w;
        if acc >= total_w * 0.5 {
            med_hz = hz;
            break;
        }
    }
    let midi = hz_to_midi(med_hz).round().clamp(12.0, 108.0) as u8;
    Some(((med_hz * 10.0).round() / 10.0, midi))
}

/// Convert a hummed melody / vocal take into a quantized `audio_core::Pattern`.
pub fn hum_to_midi_pattern(
    buf: &SampleBuffer,
    pattern_id: &str,
    opts: &HumToMidiOptions,
) -> HumToMidiResult {
    let contour = detect_pitch_contour(buf);
    let duration_s = buf.duration_s();
    let bpm = opts.bpm.clamp(30.0, 300.0);
    let sec_per_beat = 60.0 / bpm;

    let min_conf = opts.min_confidence.clamp(0.05, 0.95);
    let min_note_s = f64::from(opts.min_note_ms.max(25.0)) * 0.001;

    // 1. Apply 3-frame median filter on MIDI pitches to suppress single-frame octave glitches
    let raw_midis: Vec<Option<u8>> = contour
        .iter()
        .map(|f| {
            if f.confidence >= min_conf && f.pitch_hz >= 45.0 && f.pitch_hz <= 2_000.0 {
                let mut m = hz_to_midi(f.pitch_hz);
                if let (Some(root), Some(scale)) = (opts.scale_root_midi, opts.scale_kind) {
                    m = scale.snap_midi(m, root);
                }
                Some(m.round().clamp(24.0, 108.0) as u8)
            } else {
                None
            }
        })
        .collect();

    let mut smoothed: Vec<Option<u8>> = Vec::with_capacity(raw_midis.len());
    for i in 0..raw_midis.len() {
        let mut win = Vec::with_capacity(3);
        let lo = i.saturating_sub(1);
        let hi = (i + 1).min(raw_midis.len() - 1);
        for &cell in &raw_midis[lo..=hi] {
            if let Some(m) = cell {
                win.push(m);
            }
        }
        if win.len() >= 2 {
            win.sort_unstable();
            smoothed.push(Some(win[win.len() / 2]));
        } else {
            smoothed.push(raw_midis[i]);
        }
    }

    // 2. Segment contiguous pitch runs into candidate `(start_s, end_s, midi, avg_conf)`
    let mut segments: Vec<(f64, f64, u8, f32)> = Vec::new();
    let mut cur_midi: Option<u8> = None;
    let mut seg_start = 0.0f64;
    let mut seg_end = 0.0f64;
    let mut conf_sum = 0.0f32;
    let mut conf_cnt = 0usize;
    let frame_step_s = if contour.len() >= 2 {
        f64::from(contour[1].time_s - contour[0].time_s).clamp(0.005, 0.05)
    } else {
        0.01
    };

    for (i, frame) in contour.iter().enumerate() {
        let t_s = f64::from(frame.time_s);
        let m = smoothed[i];
        match (cur_midi, m) {
            (Some(cm), Some(nm)) if cm == nm => {
                seg_end = t_s + frame_step_s;
                conf_sum += frame.confidence;
                conf_cnt += 1;
            }
            (Some(cm), next) => {
                if seg_end - seg_start >= min_note_s {
                    segments.push((seg_start, seg_end, cm, conf_sum / conf_cnt.max(1) as f32));
                }
                if let Some(nm) = next {
                    cur_midi = Some(nm);
                    seg_start = t_s;
                    seg_end = t_s + frame_step_s;
                    conf_sum = frame.confidence;
                    conf_cnt = 1;
                } else {
                    cur_midi = None;
                    conf_sum = 0.0;
                    conf_cnt = 0;
                }
            }
            (None, Some(nm)) => {
                cur_midi = Some(nm);
                seg_start = t_s;
                seg_end = t_s + frame_step_s;
                conf_sum = frame.confidence;
                conf_cnt = 1;
            }
            (None, None) => {}
        }
    }
    if let Some(cm) = cur_midi {
        if seg_end - seg_start >= min_note_s {
            segments.push((seg_start, seg_end, cm, conf_sum / conf_cnt.max(1) as f32));
        }
    }

    // 3. Quantize to beat grid & convert to `NoteEvent`s
    let subdiv = f64::from(opts.quantize_subdivision);
    let mut events = Vec::with_capacity(segments.len());
    let mut note_names = Vec::with_capacity(segments.len());
    let mut all_midis = Vec::with_capacity(segments.len());

    for (s_t, e_t, midi, avg_conf) in segments {
        let raw_beat = (s_t / sec_per_beat).max(0.0);
        let raw_dur = ((e_t - s_t) / sec_per_beat).max(0.125);

        let (beat, duration_beats) = if subdiv > 0.0 {
            let q_beat = (raw_beat * subdiv).round() / subdiv;
            let beat = if opts.preserve_microtiming {
                raw_beat * 0.4 + q_beat * 0.6
            } else {
                q_beat
            };
            let q_dur = ((raw_dur * subdiv).round().max(1.0)) / subdiv;
            (beat, q_dur)
        } else {
            (raw_beat, raw_dur)
        };

        let velocity = (0.65 + 0.30 * avg_conf).clamp(0.5, 0.98);
        events.push(NoteEvent {
            beat: (beat * 1000.0).round() / 1000.0,
            duration_beats: (duration_beats * 1000.0).round() / 1000.0,
            note: midi,
            velocity,
            probability: 1.0,
            ratchet: 1,
            expression: None,
        });
        note_names.push(midi_to_note_name(midi));
        all_midis.push(midi);
    }

    let max_end_beat = events
        .iter()
        .map(|e| e.beat + e.duration_beats)
        .fold(duration_s / sec_per_beat, f64::max);
    // Round pattern length up to whole bars (multiples of 4 beats)
    let length_beats = ((max_end_beat / 4.0).ceil().max(1.0)) * 4.0;

    let voiced_frames = smoothed.iter().filter(|m| m.is_some()).count();
    all_midis.sort_unstable();
    let median_midi = if all_midis.is_empty() {
        estimate_root_pitch(&contour).map(|(_, m)| m)
    } else {
        Some(all_midis[all_midis.len() / 2])
    };

    HumToMidiResult {
        pattern: Pattern {
            id: pattern_id.to_string(),
            length_beats,
            steps_per_beat: opts.quantize_subdivision.max(4),
            events,
            automation: Default::default(),
        },
        voiced_frames,
        median_midi,
        note_names,
    }
}
