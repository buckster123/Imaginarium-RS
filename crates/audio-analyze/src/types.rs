//! Canonical MIR perception & audition report schemas for Imaginarium Audio Forge.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Canonical 7-band frequency energy snapshot in dBFS (matches `AUDIO_FORGE_BLUEPRINT.md`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct SevenBandsDb {
    pub sub_20_60: f32,
    pub bass_60_250: f32,
    pub low_mid_250_500: f32,
    pub mid_500_2k: f32,
    pub upper_mid_2k_6k: f32,
    pub presence_6k_12k: f32,
    pub air_12k_20k: f32,
}

impl SevenBandsDb {
    pub const NAMES: [&'static str; 7] = [
        "sub_20_60",
        "bass_60_250",
        "low_mid_250_500",
        "mid_500_2k",
        "upper_mid_2k_6k",
        "presence_6k_12k",
        "air_12k_20k",
    ];

    /// Band edges in Hz `[low_hz, high_hz)` for each of the 7 canonical bands.
    pub const EDGES_HZ: [(f32, f32); 7] = [
        (20.0, 60.0),
        (60.0, 250.0),
        (250.0, 500.0),
        (500.0, 2_000.0),
        (2_000.0, 6_000.0),
        (6_000.0, 12_000.0),
        (12_000.0, 20_000.0),
    ];

    pub fn from_array(v: [f32; 7]) -> Self {
        Self {
            sub_20_60: v[0],
            bass_60_250: v[1],
            low_mid_250_500: v[2],
            mid_500_2k: v[3],
            upper_mid_2k_6k: v[4],
            presence_6k_12k: v[5],
            air_12k_20k: v[6],
        }
    }

    pub fn as_array(&self) -> [f32; 7] {
        [
            self.sub_20_60,
            self.bass_60_250,
            self.low_mid_250_500,
            self.mid_500_2k,
            self.upper_mid_2k_6k,
            self.presence_6k_12k,
            self.air_12k_20k,
        ]
    }

    /// Normalize dB band energies (`-72 dB .. 0 dB`) into `0.0..=1.0` for
    /// `LiveTelemetryFrame.master_bands_7` (Vue Mix HUD & Mk2 Visual Forge).
    pub fn to_normalized_7(&self) -> [f32; 7] {
        let arr = self.as_array();
        let mut out = [0.0f32; 7];
        for (i, &db) in arr.iter().enumerate() {
            out[i] = ((db + 72.0) / 72.0).clamp(0.0, 1.0);
        }
        out
    }

    /// Name of the loudest frequency band.
    pub fn dominant_band(&self) -> &'static str {
        let arr = self.as_array();
        let mut best_i = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for (i, &v) in arr.iter().enumerate() {
            if v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        Self::NAMES[best_i]
    }
}

/// Master (or standalone audio) psychoacoustic & MIR telemetry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MasterAnalysis {
    /// Integrated programme loudness (ITU-R BS.1770-4 gated LUFS).
    pub integrated_lufs: f32,
    /// Maximum 3 s short-term loudness in LUFS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_term_max_lufs: Option<f32>,
    /// Maximum 400 ms momentary loudness in LUFS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub momentary_max_lufs: Option<f32>,
    /// Loudness range (LRA) in LU per EBU Tech 3342.
    pub loudness_range_lu: f32,
    /// 4x oversampled True Peak in dBTP.
    pub true_peak_dbtp: f32,
    /// Raw sample peak in dBFS.
    pub peak_dbfs: f32,
    /// RMS level in dBFS.
    pub rms_dbfs: f32,
    /// Peak-to-RMS crest factor in dB.
    pub crest_factor_db: f32,
    /// Number of samples at or above `|x| >= 0.999` (or soft-limit saturation edge).
    pub clipping_samples: usize,
    /// Mean DC offset (`max(|mean_L|, |mean_R|)`).
    pub dc_offset: f32,
    /// Full-band stereo phase correlation (`-1.0` inverted .. `+1.0` mono).
    pub stereo_correlation: f32,
    /// Low-end (`< 120 Hz`) stereo phase correlation (ideal `> 0.85`).
    pub low_end_correlation: f32,
    /// Stereo width ratio (`0.0` pure mono .. `1.0` pure side).
    pub stereo_width: f32,
    /// 7-band average spectral energy in dBFS.
    pub bands_db: SevenBandsDb,
    /// Normalized 7-band vector (`0.0..=1.0`) feeding `LiveTelemetryFrame.master_bands_7`.
    pub bands_7_norm: [f32; 7],
    /// Energy-weighted spectral centroid in Hz.
    pub spectral_centroid_hz: f32,
    /// Total detected transient onsets across the analysed clip.
    pub onset_count: usize,
    /// Dominant frequency band label.
    pub dominant_band: String,
    /// Detected fundamental pitch (Hz) on pitched sustain windows (Mk1.1 Intonation MIR).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_pitch_hz: Option<f32>,
    /// Signed intonation error in cents vs commanded MIDI pitch (populated on pitched patch auditions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuning_error_cents: Option<f32>,
    /// Harmonic purity ratio (`0.0..=1.0`: fraction of energy locked to integer harmonics of f0).
    #[serde(default)]
    pub harmonicity: f32,
    /// Spectral flatness / Wiener entropy (`0.0` pure tonal .. `1.0` white noise/buzz).
    #[serde(default)]
    pub spectral_flatness: f32,
}

/// Per-track stem MIR summary used for mix balance & clash detection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StemAnalysis {
    pub track_id: String,
    pub integrated_lufs: f32,
    pub true_peak_dbtp: f32,
    pub rms_dbfs: f32,
    pub dominant_band: String,
    pub bands_db: SevenBandsDb,
    pub stereo_correlation: f32,
    pub low_end_correlation: f32,
    pub spectral_centroid_hz: f32,
    pub onset_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub onsets_per_bar: Vec<usize>,
    /// Fraction of STFT frames above `-50 dBFS` (`0.0..=1.0`).
    pub active_ratio: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_pitch_hz: Option<f32>,
    #[serde(default)]
    pub harmonicity: f32,
    #[serde(default)]
    pub spectral_flatness: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Error,
    Warn,
    Info,
}

/// Actionable engineering diagnostic generated for text-only and multimodal agents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixDiagnostic {
    pub severity: DiagnosticSeverity,
    pub code: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<String>,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_action: Option<String>,
}

/// Complete MIR perception report returned alongside renders or standalone analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderAnalysisReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrogram_ref: Option<String>,
    pub duration_sec: f64,
    pub sample_rate: u32,
    pub master: MasterAnalysis,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stems: Vec<StemAnalysis>,
    #[serde(default)]
    pub diagnostics: Vec<MixDiagnostic>,
}

/// One note inside a custom `AuditionPhrase::Custom`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditionNote {
    pub onset_s: f64,
    pub duration_s: f64,
    pub note: u8,
    #[serde(default = "default_audition_vel")]
    pub velocity: f32,
}

fn default_audition_vel() -> f32 {
    0.85
}

/// Built-in or custom short test phrase for sub-50ms single-track patch audition.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuditionPhrase {
    /// 4-note C2/Eb2/F2/G2 bass groove (~1.0 s).
    #[default]
    BassRiffC2,
    /// Sustained C3–E3–G3 major triad (~1.0 s).
    ChordC3Maj,
    /// Rapid 16th-note minor arpeggio (~1.0 s) testing envelope punch & filter tracking.
    Arp16th,
    /// Single sustained note (`note` MIDI 0..127, `duration_s` default 0.8 s).
    SingleNote {
        #[serde(default = "default_c3")]
        note: u8,
        #[serde(default = "default_note_dur")]
        duration_s: f64,
    },
    /// Crisp percussive hit (`note` default 36, total tail 0.6 s).
    DrumHit {
        #[serde(default = "default_kick_note")]
        note: u8,
    },
    /// Explicit note list.
    Custom { notes: Vec<AuditionNote> },
}

fn default_c3() -> u8 {
    48
}
fn default_note_dur() -> f64 {
    0.8
}
fn default_kick_note() -> u8 {
    36
}

/// Request payload for `audition_track_patch`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditionRequest {
    #[serde(default)]
    pub phrase: AuditionPhrase,
    /// Temporary parameter overrides (`param_id -> f64`) applied ONLY during audition.
    #[serde(default)]
    pub param_overrides: BTreeMap<String, f64>,
    /// Deterministic audition RNG seed (defaults to `project.project_seed`).
    #[serde(default)]
    pub seed: Option<u64>,
    /// Whether to encode 24-bit WAV bytes (still fast; set false for minimal payload).
    #[serde(default)]
    pub include_wav: bool,
    /// Whether to render a compact spectrogram PNG.
    #[serde(default)]
    pub include_spectrogram: bool,
}

/// Result of a sub-50ms headless single-track patch audition.
#[derive(Debug, Clone)]
pub struct AuditionOutput {
    pub project_id: String,
    pub track_id: String,
    pub elapsed_ms: f64,
    pub duration_sec: f64,
    pub sample_rate: u32,
    pub sha256: String,
    pub analysis: MasterAnalysis,
    pub probes: BTreeMap<String, Vec<f32>>,
    pub wav_bytes: Option<Vec<u8>>,
    pub spectrogram_png: Option<Vec<u8>>,
}
