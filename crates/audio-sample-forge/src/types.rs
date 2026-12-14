//! Canonical Sample Forge types, non-destructive `SampleOp` recipe schema,
//! and 48 kHz stereo `SampleBuffer` I/O utilities.

use std::io::Cursor;

use anyhow::Context;
use audio_core::{encode_wav_24bit, Pattern, SlicePad, CANONICAL_SAMPLE_RATE};
use serde::{Deserialize, Serialize};

/// Canonical in-memory 48 kHz stereo float sample buffer.
#[derive(Debug, Clone)]
pub struct SampleBuffer {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub sample_rate: u32,
}

impl SampleBuffer {
    pub fn new_48k(left: Vec<f32>, right: Vec<f32>) -> Self {
        let len = left.len().min(right.len());
        Self {
            left: left[..len].to_vec(),
            right: right[..len].to_vec(),
            sample_rate: CANONICAL_SAMPLE_RATE,
        }
    }

    pub fn len_frames(&self) -> usize {
        self.left.len().min(self.right.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len_frames() == 0
    }

    pub fn duration_s(&self) -> f64 {
        self.len_frames() as f64 / f64::from(self.sample_rate.max(1))
    }

    /// Mono sum `0.5 * (L + R)` for pitch / onset / autocorrelation DSP.
    pub fn to_mono(&self) -> Vec<f32> {
        let n = self.len_frames();
        let mut mono = Vec::with_capacity(n);
        for i in 0..n {
            mono.push(0.5 * (self.left[i] + self.right[i]));
        }
        mono
    }

    /// Encode this buffer into deterministic 24-bit stereo WAV bytes.
    pub fn to_wav_24bit(&self) -> anyhow::Result<Vec<u8>> {
        encode_wav_24bit(&self.left, &self.right, self.sample_rate)
    }

    /// Decode any 16/24/32-bit int or 32-bit float mono/stereo WAV bytes and
    /// resample cleanly to canonical `48_000 Hz` stereo `f32`.
    pub fn from_wav_bytes_48k(wav_bytes: &[u8]) -> anyhow::Result<Self> {
        let cursor = Cursor::new(wav_bytes);
        let mut reader = hound::WavReader::new(cursor).context("open WAV bytes")?;
        let spec = reader.spec();
        let ch = spec.channels.max(1) as usize;
        let src_sr = spec.sample_rate.max(1);

        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<Result<Vec<f32>, _>>()
                .context("decode float WAV samples")?,
            hound::SampleFormat::Int => {
                let bits = spec.bits_per_sample.clamp(8, 32);
                let max_val = ((1i64 << (bits - 1)) - 1) as f32;
                reader
                    .samples::<i32>()
                    .map(|r| r.map(|s| (s as f32 / max_val).clamp(-1.0, 1.0)))
                    .collect::<Result<Vec<f32>, _>>()
                    .context("decode int WAV samples")?
            }
        };

        let frames = interleaved.len() / ch;
        let mut raw_l = Vec::with_capacity(frames);
        let mut raw_r = Vec::with_capacity(frames);
        for f in 0..frames {
            let base = f * ch;
            let l = interleaved[base];
            let r = if ch >= 2 { interleaved[base + 1] } else { l };
            raw_l.push(if l.is_finite() { l } else { 0.0 });
            raw_r.push(if r.is_finite() { r } else { 0.0 });
        }

        let (left, right) = if src_sr == CANONICAL_SAMPLE_RATE || raw_l.len() < 2 {
            (raw_l, raw_r)
        } else {
            (
                resample_cubic(&raw_l, src_sr, CANONICAL_SAMPLE_RATE),
                resample_cubic(&raw_r, src_sr, CANONICAL_SAMPLE_RATE),
            )
        };

        Ok(Self {
            left,
            right,
            sample_rate: CANONICAL_SAMPLE_RATE,
        })
    }

    /// Snap a frame index backward (within `max_back_frames`) to the nearest
    /// zero-crossing on the mono sum to eliminate edit/slice clicks.
    pub fn snap_zero_crossing_backward(&self, frame: usize, max_back_frames: usize) -> usize {
        let n = self.len_frames();
        if n < 2 {
            return 0;
        }
        let target = frame.min(n - 1);
        let lo = target.saturating_sub(max_back_frames);
        let mono_at = |i: usize| 0.5 * (self.left[i] + self.right[i]);

        for i in (lo + 1..=target).rev() {
            let a = mono_at(i - 1);
            let b = mono_at(i);
            if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
                return if a.abs() < b.abs() { i - 1 } else { i };
            }
        }
        // Fallback: minimum absolute amplitude in search window
        let mut best_i = target;
        let mut best_a = mono_at(target).abs();
        for i in lo..target {
            let a = mono_at(i).abs();
            if a < best_a {
                best_a = a;
                best_i = i;
            }
        }
        best_i
    }
}

fn resample_cubic(src: &[f32], from_sr: u32, to_sr: u32) -> Vec<f32> {
    let ratio = f64::from(from_sr) / f64::from(to_sr);
    let out_len = ((src.len() as f64) / ratio).round().max(1.0) as usize;
    let last = src.len() - 1;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let i1 = (pos.floor().max(0.0) as usize).min(last);
        let t = (pos - i1 as f64).clamp(0.0, 1.0) as f32;
        let i0 = i1.saturating_sub(1);
        let i2 = (i1 + 1).min(last);
        let i3 = (i1 + 2).min(last);
        let y0 = src[i0];
        let y1 = src[i1];
        let y2 = src[i2];
        let y3 = src[i3];
        let a0 = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
        let a1 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let a2 = -0.5 * y0 + 0.5 * y2;
        let a3 = y1;
        out.push(((a0 * t + a1) * t + a2) * t + a3);
    }
    out
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveType {
    #[default]
    Linear,
    Exp,
    Log,
    EqualPower,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleKind {
    #[default]
    Chromatic,
    Major,
    Minor,
    Dorian,
    Phrygian,
    PentatonicMajor,
    PentatonicMinor,
    HarmonicMinor,
}

impl ScaleKind {
    /// Pitch-class semitone offsets (`0..12`) belonging to this scale.
    pub fn intervals(&self) -> &'static [u8] {
        match self {
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::PentatonicMajor => &[0, 2, 4, 7, 9],
            Self::PentatonicMinor => &[0, 3, 5, 7, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
        }
    }

    /// Snap a fractional MIDI pitch to the nearest note in `(root_midi, self)`.
    pub fn snap_midi(&self, midi_f: f32, root_midi: u8) -> f32 {
        let root_pc = i32::from(root_midi) % 12;
        let base_note = midi_f.round() as i32;
        let intervals = self.intervals();
        let mut best_note = base_note;
        let mut best_dist = f32::INFINITY;
        for cand in (base_note - 6)..=(base_note + 6) {
            let rel = (cand - root_pc).rem_euclid(12) as u8;
            if intervals.contains(&rel) {
                let d = (cand as f32 - midi_f).abs();
                if d < best_dist {
                    best_dist = d;
                    best_note = cand;
                }
            }
        }
        best_note.clamp(0, 127) as f32
    }
}

/// Non-destructive Sample Forge edit recipe operation (matches `AUDIO_FORGE_BLUEPRINT.md`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SampleOp {
    /// Trim sample to `[start_ms, end_ms]` (end_ms <= 0 means keep through end).
    Trim {
        #[serde(default)]
        start_ms: f32,
        #[serde(default)]
        end_ms: f32,
        #[serde(default = "default_true")]
        snap_zero_crossing: bool,
    },
    /// Automatically strip leading/trailing silence below `threshold_db` (e.g. `-42.0 dB`).
    StripSilence {
        #[serde(default = "default_silence_thresh")]
        threshold_db: f32,
        #[serde(default = "default_pad_ms")]
        pad_ms: f32,
    },
    /// Normalize to target Integrated LUFS or peak dBFS (ceiling clamped <= -0.1 dBFS).
    Normalize {
        #[serde(default)]
        target_lufs: Option<f32>,
        #[serde(default)]
        target_peak_db: Option<f32>,
    },
    /// Apply fade-in and/or fade-out with selectable curve.
    Fade {
        #[serde(default)]
        fade_in_ms: f32,
        #[serde(default)]
        fade_out_ms: f32,
        #[serde(default)]
        curve: CurveType,
    },
    /// Reverse audio playback.
    Reverse,
    /// Independent time-stretch & pitch-shift with formant preservation (`signalsmith-stretch`).
    StretchAndPitch {
        /// Output duration multiplier (`1.0` = same length, `0.5` = 2x faster, `2.0` = half speed).
        #[serde(default = "default_one")]
        time_ratio: f32,
        /// Pitch shift in semitones (`-24.0..=24.0`).
        #[serde(default)]
        semitones: f32,
        #[serde(default = "default_true")]
        preserve_formants: bool,
    },
    /// Detect fundamental pitch via `pitch-core` and pull toward nearest scale degree.
    AutoTuneToScale {
        #[serde(default = "default_root")]
        root_midi: u8,
        #[serde(default)]
        scale: ScaleKind,
        #[serde(default = "default_one")]
        strength: f32,
    },
    /// Find highest-correlation seamless loop points & bake an equal-power crossfade.
    BuildSeamlessLoop {
        #[serde(default = "default_min_loop_ms")]
        min_loop_ms: f32,
        #[serde(default = "default_xfade_ms")]
        crossfade_ms: f32,
    },
    /// Clean 2nd-order Butterworth high-pass filter (e.g. 80 Hz mic rumble removal).
    HighPass { cutoff_hz: f32 },
    /// Clean 2nd-order Butterworth low-pass filter.
    LowPass { cutoff_hz: f32 },
}

fn default_true() -> bool {
    true
}
fn default_silence_thresh() -> f32 {
    -42.0
}
fn default_pad_ms() -> f32 {
    12.0
}
fn default_one() -> f32 {
    1.0
}
fn default_root() -> u8 {
    60
}
fn default_min_loop_ms() -> f32 {
    200.0
}
fn default_xfade_ms() -> f32 {
    25.0
}

/// Complete MIR + Sample Forge inspection summary for a registered sample.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleInspectReport {
    pub sample_id: String,
    pub duration_s: f64,
    pub sample_rate: u32,
    pub frames: usize,
    pub peak_dbfs: f32,
    pub rms_dbfs: f32,
    pub integrated_lufs: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_pitch_hz: Option<f32>,
    pub recommended_root_midi: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub detected_notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_bpm: Option<f64>,
    pub transient_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggested_slices: Vec<SlicePad>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_points: Option<(usize, usize)>,
}

/// Options controlling vocal / hum-to-MIDI quantization (`pitch-core`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HumToMidiOptions {
    #[serde(default = "default_bpm")]
    pub bpm: f64,
    /// Grid subdivision per beat (`4` = 16th notes, `2` = 8th notes, `0` = free timing).
    #[serde(default = "default_subdiv")]
    pub quantize_subdivision: u8,
    /// Minimum contiguous voiced note duration in ms.
    #[serde(default = "default_min_note_ms")]
    pub min_note_ms: f32,
    /// Minimum voiced confidence (`0.0..=1.0`).
    #[serde(default = "default_min_conf")]
    pub min_confidence: f32,
    /// If true, preserves slight human microtiming instead of hard-snapping onsets.
    #[serde(default)]
    pub preserve_microtiming: bool,
    /// Optional scale quantization `(root_midi, ScaleKind)`.
    #[serde(default)]
    pub scale_root_midi: Option<u8>,
    #[serde(default)]
    pub scale_kind: Option<ScaleKind>,
}

fn default_bpm() -> f64 {
    128.0
}
fn default_subdiv() -> u8 {
    4
}
fn default_min_note_ms() -> f32 {
    70.0
}
fn default_min_conf() -> f32 {
    0.25
}

impl Default for HumToMidiOptions {
    fn default() -> Self {
        Self {
            bpm: default_bpm(),
            quantize_subdivision: default_subdiv(),
            min_note_ms: default_min_note_ms(),
            min_confidence: default_min_conf(),
            preserve_microtiming: false,
            scale_root_midi: None,
            scale_kind: None,
        }
    }
}

/// Output of `hum_to_midi_pattern`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HumToMidiResult {
    pub pattern: Pattern,
    pub voiced_frames: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_midi: Option<u8>,
    #[serde(default)]
    pub note_names: Vec<String>,
}

/// Convert a MIDI note number (`0..=127`) into a standard name like `"F#3"` or `"C4"`.
pub fn midi_to_note_name(midi: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let pc = (midi % 12) as usize;
    let oct = (i32::from(midi) / 12) - 1;
    format!("{}{}", NAMES[pc], oct)
}

/// Convert frequency in Hz to fractional MIDI note number (`A4 = 440 Hz = 69.0`).
pub fn hz_to_midi(hz: f32) -> f32 {
    if hz <= 1.0 {
        0.0
    } else {
        69.0 + 12.0 * (hz / 440.0).log2()
    }
}
