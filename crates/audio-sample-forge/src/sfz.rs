//! Milestone 4 Pure-Rust SFZ v1/v2 Multi-Sampled Instrument Engine (`sfz_sampler`).
//!
//! Zero copyleft (100% native Rust + `hound`). Parses `<control>`, `<global>`, `<group>`,
//! `<region>`, `#define` macros, and core SFZ v1/v2 opcodes:
//! - `sample`, `default_path`
//! - `key`, `lokey`, `hikey`, `pitch_keycenter`, `tune`, `transpose` (supports MIDI note names `c4`, `f#3`, `bb2`)
//! - `lovel`, `hivel`, `amp_veltrack`
//! - `seq_length`, `seq_position`, `lorand`, `hirand`
//! - `ampeg_attack`, `ampeg_decay`, `ampeg_sustain`, `ampeg_release`, `volume`, `pan`
//! - `loop_mode` (`no_loop`, `one_shot`, `loop_continuous`, `loop_sustain`), `loop_start`, `loop_end`, `offset`, `end`
//! - `trigger` (`attack`, `release`)
//! - `cutoff`, `resonance`, `fil_type` (`lpf_2p`, `hpf_2p`, `bpf_2p`)
//! - `group`, `off_by` choke groups
//!
//! All WAV files are preloaded off the audio thread into a deduplicated `Arc<SamplePool>`.
//! Audio rendering (`process_block`) performs **zero heap allocations** with cubic Hermite
//! interpolation and per-voice 2-pole Cytomic TPT SVF filtering.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, SeededRng, UniversalSynth,
    CANONICAL_SAMPLE_RATE,
};

const MAX_SFZ_VOICES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SfzLoopMode {
    #[default]
    NoLoop,
    OneShot,
    LoopContinuous,
    LoopSustain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SfzTrigger {
    #[default]
    Attack,
    Release,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SfzFilterType {
    #[default]
    Lpf2p,
    Hpf2p,
    Bpf2p,
}

/// Parsed SFZ region with all inherited `<global>` and `<group>` opcodes resolved.
#[derive(Debug, Clone)]
pub struct SfzRegion {
    pub sample: String,
    pub lokey: u8,
    pub hikey: u8,
    pub pitch_keycenter: u8,
    pub tune_cents: f32,
    pub transpose: i32,
    pub lovel: u8,
    pub hivel: u8,
    pub amp_veltrack: f32,
    pub seq_length: u32,
    pub seq_position: u32,
    pub lorand: f32,
    pub hirand: f32,
    pub ampeg_attack: f32,
    pub ampeg_decay: f32,
    pub ampeg_sustain: f32,
    pub ampeg_release: f32,
    pub volume_db: f32,
    pub pan: f32,
    pub loop_mode: SfzLoopMode,
    pub loop_start: Option<usize>,
    pub loop_end: Option<usize>,
    pub offset: usize,
    pub end: Option<usize>,
    pub trigger: SfzTrigger,
    pub cutoff_hz: Option<f32>,
    pub resonance_db: f32,
    pub fil_type: SfzFilterType,
    pub group: Option<u32>,
    pub off_by: Option<u32>,
}

impl Default for SfzRegion {
    fn default() -> Self {
        Self {
            sample: String::new(),
            lokey: 0,
            hikey: 127,
            pitch_keycenter: 60,
            tune_cents: 0.0,
            transpose: 0,
            lovel: 0,
            hivel: 127,
            amp_veltrack: 100.0,
            seq_length: 1,
            seq_position: 1,
            lorand: 0.0,
            hirand: 1.0,
            ampeg_attack: 0.003,
            ampeg_decay: 0.05,
            ampeg_sustain: 100.0,
            ampeg_release: 0.12,
            volume_db: 0.0,
            pan: 0.0,
            loop_mode: SfzLoopMode::NoLoop,
            loop_start: None,
            loop_end: None,
            offset: 0,
            end: None,
            trigger: SfzTrigger::Attack,
            cutoff_hz: None,
            resonance_db: 0.0,
            fil_type: SfzFilterType::Lpf2p,
            group: None,
            off_by: None,
        }
    }
}

/// Complete parsed SFZ document.
#[derive(Debug, Clone)]
pub struct SfzDocument {
    pub default_path: String,
    pub regions: Vec<SfzRegion>,
}

/// Parse a MIDI note number (`0..=127`) or note name (`c4`, `F#3`, `Bb2`, `c-1`).
pub fn parse_sfz_note(raw: &str) -> Option<u8> {
    let s = raw.trim();
    if let Ok(n) = s.parse::<i32>() {
        return Some(n.clamp(0, 127) as u8);
    }
    let bytes = s.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let base = match bytes[0].to_ascii_lowercase() {
        b'c' => 0i32,
        b'd' => 2,
        b'e' => 4,
        b'f' => 5,
        b'g' => 7,
        b'a' => 9,
        b'b' => 11,
        _ => return None,
    };
    let (acc, oct_str) = match bytes.get(1).copied() {
        Some(b'#') => (1, &s[2..]),
        Some(b'b') | Some(b'B') => (-1, &s[2..]),
        _ => (0, &s[1..]),
    };
    let oct: i32 = oct_str.parse().ok()?;
    // Standard SFZ convention: C4 = 60 -> (oct + 1) * 12 + base + acc
    Some(((oct + 1) * 12 + base + acc).clamp(0, 127) as u8)
}

fn apply_opcode(reg: &mut SfzRegion, key: &str, val: &str) {
    let k = key.trim().to_ascii_lowercase();
    let v = val.trim();
    match k.as_str() {
        "sample" => reg.sample = v.replace('\\', "/"),
        "key" => {
            if let Some(n) = parse_sfz_note(v) {
                reg.lokey = n;
                reg.hikey = n;
                reg.pitch_keycenter = n;
            }
        }
        "lokey" => {
            if let Some(n) = parse_sfz_note(v) {
                reg.lokey = n;
            }
        }
        "hikey" => {
            if let Some(n) = parse_sfz_note(v) {
                reg.hikey = n;
            }
        }
        "pitch_keycenter" => {
            if let Some(n) = parse_sfz_note(v) {
                reg.pitch_keycenter = n;
            }
        }
        "tune" => {
            if let Ok(c) = v.parse::<f32>() {
                reg.tune_cents = c.clamp(-1200.0, 1200.0);
            }
        }
        "transpose" => {
            if let Ok(t) = v.parse::<i32>() {
                reg.transpose = t.clamp(-48, 48);
            }
        }
        "lovel" => {
            if let Ok(n) = v.parse::<u8>() {
                reg.lovel = n.min(127);
            }
        }
        "hivel" => {
            if let Ok(n) = v.parse::<u8>() {
                reg.hivel = n.min(127);
            }
        }
        "amp_veltrack" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.amp_veltrack = x.clamp(-100.0, 100.0);
            }
        }
        "seq_length" => {
            if let Ok(n) = v.parse::<u32>() {
                reg.seq_length = n.max(1);
            }
        }
        "seq_position" => {
            if let Ok(n) = v.parse::<u32>() {
                reg.seq_position = n.max(1);
            }
        }
        "lorand" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.lorand = x.clamp(0.0, 1.0);
            }
        }
        "hirand" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.hirand = x.clamp(0.0, 1.0);
            }
        }
        "ampeg_attack" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.ampeg_attack = x.clamp(0.0005, 10.0);
            }
        }
        "ampeg_decay" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.ampeg_decay = x.clamp(0.001, 20.0);
            }
        }
        "ampeg_sustain" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.ampeg_sustain = x.clamp(0.0, 100.0);
            }
        }
        "ampeg_release" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.ampeg_release = x.clamp(0.001, 20.0);
            }
        }
        "volume" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.volume_db = x.clamp(-96.0, 24.0);
            }
        }
        "pan" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.pan = (x / 100.0).clamp(-1.0, 1.0);
            }
        }
        "loop_mode" => {
            reg.loop_mode = match v.to_ascii_lowercase().as_str() {
                "one_shot" => SfzLoopMode::OneShot,
                "loop_continuous" => SfzLoopMode::LoopContinuous,
                "loop_sustain" => SfzLoopMode::LoopSustain,
                _ => SfzLoopMode::NoLoop,
            };
        }
        "loop_start" => {
            if let Ok(n) = v.parse::<usize>() {
                reg.loop_start = Some(n);
            }
        }
        "loop_end" => {
            if let Ok(n) = v.parse::<usize>() {
                reg.loop_end = Some(n);
            }
        }
        "offset" => {
            if let Ok(n) = v.parse::<usize>() {
                reg.offset = n;
            }
        }
        "end" => {
            if let Ok(n) = v.parse::<usize>() {
                reg.end = Some(n);
            }
        }
        "trigger" => {
            reg.trigger = if v.eq_ignore_ascii_case("release") {
                SfzTrigger::Release
            } else {
                SfzTrigger::Attack
            };
        }
        "cutoff" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.cutoff_hz = Some(x.clamp(20.0, 22_000.0));
            }
        }
        "resonance" => {
            if let Ok(x) = v.parse::<f32>() {
                reg.resonance_db = x.clamp(0.0, 36.0);
            }
        }
        "fil_type" => {
            reg.fil_type = match v.to_ascii_lowercase().as_str() {
                "hpf_2p" | "hpf_1p" | "hpf_4p" => SfzFilterType::Hpf2p,
                "bpf_2p" | "bpf_1p" => SfzFilterType::Bpf2p,
                _ => SfzFilterType::Lpf2p,
            };
        }
        "group" => {
            if let Ok(n) = v.parse::<u32>() {
                reg.group = Some(n);
            }
        }
        "off_by" => {
            if let Ok(n) = v.parse::<u32>() {
                reg.off_by = Some(n);
            }
        }
        _ => {}
    }
}

/// Tokenize an SFZ section body into `(opcode, value)` pairs, correctly preserving
/// spaces inside `sample=path with spaces.wav` and `default_path=my folder/`.
fn parse_opcodes_line(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    // Find all `identifier=` occurrences in `text`
    let bytes = text.as_bytes();
    let mut starts: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            // Walk back across valid opcode identifier chars
            let mut k_start = i;
            while k_start > 0 {
                let c = bytes[k_start - 1];
                if c.is_ascii_alphanumeric() || c == b'_' {
                    k_start -= 1;
                } else {
                    break;
                }
            }
            if k_start < i && (k_start == 0 || bytes[k_start - 1].is_ascii_whitespace()) {
                starts.push((k_start, i));
            }
        }
        i += 1;
    }
    for idx in 0..starts.len() {
        let (k_start, eq_pos) = starts[idx];
        let v_end = starts.get(idx + 1).map(|&(ns, _)| ns).unwrap_or(text.len());
        let key = text[k_start..eq_pos].trim().to_string();
        let val = text[eq_pos + 1..v_end].trim().to_string();
        if !key.is_empty() {
            pairs.push((key, val));
        }
    }
    pairs
}

/// Parse an SFZ v1/v2 text document into resolved `SfzRegion` entries.
pub fn parse_sfz(src: &str) -> SfzDocument {
    // 1. Strip `//` comments and collect `#define $KEY VALUE` macros
    let mut defines: Vec<(String, String)> = Vec::new();
    let mut cleaned = String::with_capacity(src.len());
    for raw_line in src.lines() {
        let line = match raw_line.find("//") {
            Some(pos) => &raw_line[..pos],
            None => raw_line,
        }
        .trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#define") {
            let mut parts = rest.trim().splitn(2, char::is_whitespace);
            if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                let key = k.trim();
                if !key.is_empty() && defines.len() < 256 {
                    defines.push((key.to_string(), v.trim().to_string()));
                }
            }
            continue;
        }
        cleaned.push_str(line);
        cleaned.push('\n');
    }
    const MAX_SFZ_EXPANDED_BYTES: usize = 1024 * 1024;
    if cleaned.len() > MAX_SFZ_EXPANDED_BYTES {
        return SfzDocument {
            default_path: String::new(),
            regions: Vec::new(),
        };
    }
    for (k, v) in &defines {
        let count = cleaned.matches(k.as_str()).count();
        if count > 0 {
            let projected = cleaned
                .len()
                .saturating_sub(count.saturating_mul(k.len()))
                .saturating_add(count.saturating_mul(v.len()));
            if projected > MAX_SFZ_EXPANDED_BYTES {
                return SfzDocument {
                    default_path: String::new(),
                    regions: Vec::new(),
                };
            }
            cleaned = cleaned.replace(k, v);
        }
    }

    // 2. Walk `<header>` sections cleanly
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Control,
        Global,
        Group,
        Region,
    }

    let mut default_path = String::new();
    let mut global_tmpl = SfzRegion::default();
    let mut group_tmpl = SfzRegion::default();
    let mut cur_region: Option<SfzRegion> = None;
    let mut regions = Vec::new();
    let mut section = Section::None;

    let mut cursor = 0usize;
    let bytes = cleaned.as_bytes();
    while cursor < bytes.len() {
        if bytes[cursor] == b'<' {
            if let Some(close_rel) = cleaned[cursor..].find('>') {
                let header = cleaned[cursor + 1..cursor + close_rel]
                    .trim()
                    .to_ascii_lowercase();
                cursor += close_rel + 1;
                if let Some(reg) = cur_region.take() {
                    if !reg.sample.is_empty() {
                        regions.push(reg);
                    }
                }
                section = match header.as_str() {
                    "control" => Section::Control,
                    "global" => {
                        global_tmpl = SfzRegion::default();
                        Section::Global
                    }
                    "group" => {
                        group_tmpl = global_tmpl.clone();
                        Section::Group
                    }
                    "region" => {
                        cur_region = Some(group_tmpl.clone());
                        Section::Region
                    }
                    _ => Section::None,
                };
                continue;
            }
        }
        let next_hdr = cleaned[cursor..]
            .find('<')
            .map(|r| cursor + r)
            .unwrap_or(cleaned.len());
        let body = &cleaned[cursor..next_hdr];
        cursor = next_hdr;

        for (k, v) in parse_opcodes_line(body) {
            match section {
                Section::Control => {
                    if k.eq_ignore_ascii_case("default_path") {
                        default_path = v.replace('\\', "/");
                    }
                }
                Section::Global => {
                    apply_opcode(&mut global_tmpl, &k, &v);
                    group_tmpl = global_tmpl.clone();
                }
                Section::Group => apply_opcode(&mut group_tmpl, &k, &v),
                Section::Region => {
                    if let Some(ref mut r) = cur_region {
                        apply_opcode(r, &k, &v);
                    }
                }
                Section::None => {}
            }
        }
    }
    if let Some(reg) = cur_region.take() {
        if !reg.sample.is_empty() {
            regions.push(reg);
        }
    }

    SfzDocument {
        default_path,
        regions,
    }
}

/// Decoded stereo audio sample held in an immutable `Arc<SamplePool>`.
#[derive(Debug, Clone)]
pub struct SfzSample {
    pub sample_rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl SfzSample {
    pub fn len_frames(&self) -> usize {
        self.left.len().min(self.right.len())
    }
}

/// Preloaded, deduplicated pool of WAV samples shared across regions/voices off the audio thread.
#[derive(Debug, Default)]
pub struct SamplePool {
    samples: BTreeMap<String, Arc<SfzSample>>,
}

impl SamplePool {
    pub fn preload_document(base_dir: &Path, doc: &SfzDocument) -> anyhow::Result<Arc<Self>> {
        let canon_base = std::fs::canonicalize(base_dir).map_err(|e| {
            anyhow::anyhow!(
                "failed to canonicalize SFZ base directory '{}': {e}",
                base_dir.display()
            )
        })?;
        let mut samples = BTreeMap::new();
        for reg in &doc.regions {
            if reg.sample.is_empty() || samples.contains_key(&reg.sample) {
                continue;
            }
            let rel = if doc.default_path.is_empty() {
                reg.sample.clone()
            } else if doc.default_path.ends_with('/') || doc.default_path.ends_with('\\') {
                format!("{}{}", doc.default_path, reg.sample)
            } else {
                format!("{}/{}", doc.default_path, reg.sample)
            };
            let rel_norm = rel.replace('\\', "/");
            let rel_path = Path::new(&rel_norm);
            if rel_path.is_absolute()
                || rel_path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                anyhow::bail!(
                    "SFZ sample path '{}' escapes instrument directory '{}'",
                    rel,
                    base_dir.display()
                );
            }
            let candidate = canon_base.join(rel_path);
            let canon_sample = std::fs::canonicalize(&candidate).map_err(|e| {
                anyhow::anyhow!(
                    "failed to resolve SFZ sample '{}': {e}",
                    candidate.display()
                )
            })?;
            if !canon_sample.starts_with(&canon_base) {
                anyhow::bail!(
                    "SFZ sample '{}' escaped base directory '{}'",
                    canon_sample.display(),
                    canon_base.display()
                );
            }
            let loaded = load_wav_stereo(&canon_sample)?;
            samples.insert(reg.sample.clone(), Arc::new(loaded));
        }
        Ok(Arc::new(Self { samples }))
    }

    pub fn get(&self, key: &str) -> Option<&Arc<SfzSample>> {
        self.samples.get(key)
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

fn load_wav_stereo(path: &Path) -> anyhow::Result<SfzSample> {
    let mut reader = hound::WavReader::open(path)
        .with_context(|| format!("open SFZ WAV sample '{}'", path.display()))?;
    let spec = reader.spec();
    let ch = spec.channels.max(1) as usize;
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .context("read float SFZ WAV")?,
        hound::SampleFormat::Int => {
            let max_v = ((1i64 << (spec.bits_per_sample.saturating_sub(1).min(31))) - 1) as f32;
            reader
                .samples::<i32>()
                .map(|r| r.map(|s| s as f32 / max_v.max(1.0)))
                .collect::<Result<Vec<_>, _>>()
                .context("read int SFZ WAV")?
        }
    };
    let frames = interleaved.len() / ch;
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for i in 0..frames {
        let l = interleaved[i * ch];
        let r = if ch >= 2 { interleaved[i * ch + 1] } else { l };
        left.push(if l.is_finite() { l } else { 0.0 });
        right.push(if r.is_finite() { r } else { 0.0 });
    }
    Ok(SfzSample {
        sample_rate: spec.sample_rate.max(8_000),
        left,
        right,
    })
}

/// 4-point cubic Hermite interpolation (audio-thread safe, zero allocs).
#[inline]
fn cubic_hermite(buf: &[f32], pos: f64) -> f32 {
    let n = buf.len();
    if n == 0 {
        return 0.0;
    }
    let idx = pos.floor() as isize;
    let frac = (pos - idx as f64) as f32;
    let get = |k: isize| buf[k.clamp(0, (n - 1) as isize) as usize];
    let y0 = get(idx - 1);
    let y1 = get(idx);
    let y2 = get(idx + 1);
    let y3 = get(idx + 2);
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * frac + c2) * frac + c1) * frac + c0
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SfzEnvStage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone)]
struct SfzVoice {
    active: bool,
    note: u8,
    region_idx: usize,
    sample: Option<Arc<SfzSample>>,
    pos: f64,
    rate: f64,
    end_frame: usize,
    loop_mode: SfzLoopMode,
    loop_start: usize,
    loop_end: usize,
    gain: f32,
    pan_l: f32,
    pan_r: f32,
    stage: SfzEnvStage,
    env: f32,
    attack_s: f32,
    decay_s: f32,
    sustain: f32,
    release_s: f32,
    cutoff_hz: f32,
    resonance_q: f32,
    fil_type: SfzFilterType,
    ic1_l: f32,
    ic2_l: f32,
    ic1_r: f32,
    ic2_r: f32,
    age: u64,
}

impl SfzVoice {
    fn empty() -> Self {
        Self {
            active: false,
            note: 0,
            region_idx: 0,
            sample: None,
            pos: 0.0,
            rate: 1.0,
            end_frame: 0,
            loop_mode: SfzLoopMode::NoLoop,
            loop_start: 0,
            loop_end: 0,
            gain: 1.0,
            pan_l: 0.707,
            pan_r: 0.707,
            stage: SfzEnvStage::Idle,
            env: 0.0,
            attack_s: 0.003,
            decay_s: 0.05,
            sustain: 1.0,
            release_s: 0.12,
            cutoff_hz: 0.0,
            resonance_q: 0.707,
            fil_type: SfzFilterType::Lpf2p,
            ic1_l: 0.0,
            ic2_l: 0.0,
            ic1_r: 0.0,
            ic2_r: 0.0,
            age: 0,
        }
    }
}

/// Pure-Rust SFZ v1/v2 Polyphonic Sampler (`UniversalSynth`).
pub struct SfzSamplerSynth {
    name: String,
    regions: Vec<SfzRegion>,
    pool: Arc<SamplePool>,
    voices: Vec<SfzVoice>,
    rr_counters: [u32; 128],
    age_counter: u64,
    // Global macro overrides
    global_cutoff_hz: f32,
    global_resonance: f32,
    global_attack_scale: f32,
    global_release_scale: f32,
    global_gain: f32,
    last_active_voices: f32,
}

impl SfzSamplerSynth {
    /// Load an `.sfz` instrument file and preload all referenced samples off the audio thread.
    pub fn from_sfz_file(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let p = path.as_ref();
        let src = std::fs::read_to_string(p)
            .with_context(|| format!("read SFZ instrument '{}'", p.display()))?;
        let base_dir = p.parent().unwrap_or_else(|| Path::new("."));
        let doc = parse_sfz(&src);
        let pool = SamplePool::preload_document(base_dir, &doc)?;
        let name = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("sfz_sampler")
            .to_string();
        Ok(Self::from_parts(name, doc.regions, pool))
    }

    pub fn from_parts(name: String, regions: Vec<SfzRegion>, pool: Arc<SamplePool>) -> Self {
        Self {
            name,
            regions,
            pool,
            voices: (0..MAX_SFZ_VOICES).map(|_| SfzVoice::empty()).collect(),
            rr_counters: [0; 128],
            age_counter: 0,
            global_cutoff_hz: 20_000.0,
            global_resonance: 0.0,
            global_attack_scale: 1.0,
            global_release_scale: 1.0,
            global_gain: 1.0,
            last_active_voices: 0.0,
        }
    }

    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    pub fn pool_sample_count(&self) -> usize {
        self.pool.len()
    }

    fn alloc_voice(&mut self) -> usize {
        if let Some(i) = self.voices.iter().position(|v| !v.active) {
            return i;
        }
        self.voices
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| v.age)
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn trigger_matching(
        &mut self,
        note: u8,
        midi_pitch: f64,
        velocity: f32,
        seed: u64,
        trigger: SfzTrigger,
    ) {
        let vel_midi = (velocity.clamp(0.0, 1.0) * 127.0).round() as u8;
        let rr_step = self.rr_counters[note.min(127) as usize];
        if trigger == SfzTrigger::Attack {
            self.rr_counters[note.min(127) as usize] = rr_step.wrapping_add(1);
        }
        let mut rng = SeededRng::new(seed ^ 0x5F20_1001);
        let rand_val = rng.next_f32();

        // Collect matching region indices (stack-friendly small scan)
        let mut matched = [0usize; 16];
        let mut matched_n = 0usize;

        for (idx, reg) in self.regions.iter().enumerate() {
            if reg.trigger != trigger {
                continue;
            }
            if note < reg.lokey || note > reg.hikey {
                continue;
            }
            if vel_midi < reg.lovel || vel_midi > reg.hivel {
                continue;
            }
            if reg.seq_length > 1 {
                let expected = (rr_step % reg.seq_length) + 1;
                if reg.seq_position != expected {
                    continue;
                }
            }
            if rand_val < reg.lorand || rand_val >= reg.hirand {
                continue;
            }
            if matched_n < matched.len() {
                matched[matched_n] = idx;
                matched_n += 1;
            }
        }

        for &r_idx in &matched[..matched_n] {
            let reg = self.regions[r_idx].clone();
            let Some(sample) = self.pool.get(&reg.sample).cloned() else {
                continue;
            };
            let total_frames = sample.len_frames();
            if total_frames < 2 {
                continue;
            }

            // Choke any active voices whose `off_by` matches this region's `group`
            if let Some(grp) = reg.group {
                for v in &mut self.voices {
                    if v.active {
                        if let Some(vr) = self.regions.get(v.region_idx) {
                            if vr.off_by == Some(grp) {
                                v.stage = SfzEnvStage::Release;
                                v.release_s = v.release_s.min(0.015);
                            }
                        }
                    }
                }
            }

            let semi = (midi_pitch - f64::from(reg.pitch_keycenter))
                + f64::from(reg.transpose)
                + f64::from(reg.tune_cents) / 100.0;
            let pitch_ratio = 2.0f64.powf(semi / 12.0);
            let sr_ratio = f64::from(sample.sample_rate) / f64::from(CANONICAL_SAMPLE_RATE);

            let vel_track = (reg.amp_veltrack / 100.0).clamp(0.0, 1.0);
            let vel_gain = (1.0 - vel_track) + vel_track * velocity.clamp(0.05, 1.0);
            let vol_lin = 10.0f32.powf(reg.volume_db / 20.0);
            let gain = vel_gain * vol_lin;

            let theta = (reg.pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
            let pan_l = theta.cos();
            let pan_r = theta.sin();

            let start = reg.offset.min(total_frames - 1);
            let end_frame = reg
                .end
                .map(|e| e.min(total_frames))
                .unwrap_or(total_frames)
                .max(start + 1);
            let loop_start = reg.loop_start.unwrap_or(start).min(end_frame - 1);
            let loop_end = reg
                .loop_end
                .unwrap_or(end_frame)
                .min(end_frame)
                .max(loop_start + 1);

            let reg_cut = reg.cutoff_hz.unwrap_or(20_000.0);
            let eff_cut = reg_cut.min(self.global_cutoff_hz);
            let res_q = (0.707 * 10.0f32.powf(reg.resonance_db / 24.0)
                + self.global_resonance * 4.0)
                .clamp(0.5, 10.0);

            self.age_counter = self.age_counter.wrapping_add(1);
            let slot = self.alloc_voice();
            self.voices[slot] = SfzVoice {
                active: true,
                note,
                region_idx: r_idx,
                sample: Some(sample),
                pos: start as f64,
                rate: pitch_ratio * sr_ratio,
                end_frame,
                loop_mode: reg.loop_mode,
                loop_start,
                loop_end,
                gain,
                pan_l,
                pan_r,
                stage: SfzEnvStage::Attack,
                env: 0.0,
                attack_s: (reg.ampeg_attack * self.global_attack_scale).clamp(0.0005, 10.0),
                decay_s: reg.ampeg_decay.clamp(0.001, 20.0),
                sustain: (reg.ampeg_sustain / 100.0).clamp(0.0, 1.0),
                release_s: (reg.ampeg_release * self.global_release_scale).clamp(0.001, 20.0),
                cutoff_hz: if eff_cut < 19_500.0 { eff_cut } else { 0.0 },
                resonance_q: res_q,
                fil_type: reg.fil_type,
                ic1_l: 0.0,
                ic2_l: 0.0,
                ic1_r: 0.0,
                ic2_r: 0.0,
                age: self.age_counter,
            };
        }
    }
}

impl UniversalSynth for SfzSamplerSynth {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: "sfz_sampler".into(),
            display_name: format!("SFZ Sampler ({})", self.name),
            category: "sampler".into(),
            max_polyphony: MAX_SFZ_VOICES as u8,
            controls: vec![
                ControlSpec {
                    id: "cutoff_hz".into(),
                    label: "Filter Cutoff".into(),
                    group: "Filter".into(),
                    default: ControlValue::Float { value: 20_000.0 },
                    min: Some(40.0),
                    max: Some(20_000.0),
                    unit: Some("Hz".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "resonance".into(),
                    label: "Resonance".into(),
                    group: "Filter".into(),
                    default: ControlValue::Float { value: 0.0 },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: None,
                    variants: vec![],
                },
                ControlSpec {
                    id: "attack_scale".into(),
                    label: "Attack Scale".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float { value: 1.0 },
                    min: Some(0.1),
                    max: Some(8.0),
                    unit: Some("x".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "release_scale".into(),
                    label: "Release Scale".into(),
                    group: "Envelope".into(),
                    default: ControlValue::Float { value: 1.0 },
                    min: Some(0.1),
                    max: Some(8.0),
                    unit: Some("x".into()),
                    variants: vec![],
                },
                ControlSpec {
                    id: "gain_db".into(),
                    label: "Output Gain".into(),
                    group: "Output".into(),
                    default: ControlValue::Float { value: 0.0 },
                    min: Some(-36.0),
                    max: Some(18.0),
                    unit: Some("dB".into()),
                    variants: vec![],
                },
            ],
            macros: vec![],
            probes: vec![ProbeSpec {
                id: "active_voices".into(),
                label: "Active SFZ Voices".into(),
                unit: "count".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.trigger_matching(note, f64::from(note), velocity, seed, SfzTrigger::Attack);
    }

    fn note_on_microtonal(&mut self, key_id: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.trigger_matching(key_id, midi_pitch, velocity, seed, SfzTrigger::Attack);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active && v.note == note && v.loop_mode != SfzLoopMode::OneShot {
                v.stage = SfzEnvStage::Release;
            }
        }
        // Launch any `trigger=release` regions (e.g. piano key-off / fret noise)!
        self.trigger_matching(
            note,
            f64::from(note),
            0.7,
            u64::from(note) ^ 0xBEEF,
            SfzTrigger::Release,
        );
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        if !v.is_finite() {
            return false;
        }
        match param_id {
            "cutoff_hz" | "cutoff" => self.global_cutoff_hz = (v as f32).clamp(40.0, 20_000.0),
            "resonance" => self.global_resonance = (v as f32).clamp(0.0, 1.0),
            "attack_scale" => self.global_attack_scale = (v as f32).clamp(0.1, 8.0),
            "release_scale" => self.global_release_scale = (v as f32).clamp(0.1, 8.0),
            "gain_db" => self.global_gain = 10.0f32.powf((v.clamp(-36.0, 18.0) as f32) / 20.0),
            _ => return false,
        }
        true
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        let sr = sample_rate.max(8_000) as f32;
        let host_scale = f64::from(CANONICAL_SAMPLE_RATE) / f64::from(sample_rate.max(8_000));
        let mut active_count = 0usize;

        for i in 0..n {
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;

            for v in &mut self.voices {
                if !v.active {
                    continue;
                }
                let Some(ref smp) = v.sample else {
                    v.active = false;
                    continue;
                };

                // Envelope tick
                match v.stage {
                    SfzEnvStage::Idle => {
                        v.active = false;
                        continue;
                    }
                    SfzEnvStage::Attack => {
                        v.env += 1.0 / (v.attack_s * sr).max(1.0);
                        if v.env >= 1.0 {
                            v.env = 1.0;
                            v.stage = SfzEnvStage::Decay;
                        }
                    }
                    SfzEnvStage::Decay => {
                        let step = (1.0 - v.sustain) / (v.decay_s * sr).max(1.0);
                        v.env -= step;
                        if v.env <= v.sustain {
                            v.env = v.sustain;
                            v.stage = SfzEnvStage::Sustain;
                        }
                    }
                    SfzEnvStage::Sustain => {}
                    SfzEnvStage::Release => {
                        let step = v.env.max(0.05) / (v.release_s * sr).max(1.0);
                        v.env -= step;
                        if v.env <= 1e-4 {
                            v.env = 0.0;
                            v.stage = SfzEnvStage::Idle;
                            v.active = false;
                            continue;
                        }
                    }
                }

                let mut sl = cubic_hermite(&smp.left, v.pos);
                let mut sr_s = cubic_hermite(&smp.right, v.pos);

                // Optional per-voice TPT ZDF SVF filter
                if v.cutoff_hz >= 25.0 && v.cutoff_hz < sr * 0.45 {
                    let g = (std::f32::consts::PI * v.cutoff_hz / sr).tan();
                    let k = 1.0 / v.resonance_q;
                    let a1 = 1.0 / (1.0 + g * (g + k));
                    let a2 = g * a1;
                    let a3 = g * a2;

                    let v3l = sl - v.ic2_l;
                    let v1l = a1 * v.ic1_l + a2 * v3l;
                    let v2l = v.ic2_l + a2 * v.ic1_l + a3 * v3l;
                    v.ic1_l = 2.0 * v1l - v.ic1_l;
                    v.ic2_l = 2.0 * v2l - v.ic2_l;

                    let v3r = sr_s - v.ic2_r;
                    let v1r = a1 * v.ic1_r + a2 * v3r;
                    let v2r = v.ic2_r + a2 * v.ic1_r + a3 * v3r;
                    v.ic1_r = 2.0 * v1r - v.ic1_r;
                    v.ic2_r = 2.0 * v2r - v.ic2_r;

                    (sl, sr_s) = match v.fil_type {
                        SfzFilterType::Lpf2p => (v2l, v2r),
                        SfzFilterType::Bpf2p => (v1l, v1r),
                        SfzFilterType::Hpf2p => (sl - k * v1l - v2l, sr_s - k * v1r - v2r),
                    };
                }

                let amp = v.env * v.gain * self.global_gain;
                sum_l += sl * amp * v.pan_l;
                sum_r += sr_s * amp * v.pan_r;

                // Advance playback head
                v.pos += v.rate * host_scale;
                let loop_active = match v.loop_mode {
                    SfzLoopMode::LoopContinuous => true,
                    SfzLoopMode::LoopSustain => v.stage != SfzEnvStage::Release,
                    SfzLoopMode::NoLoop | SfzLoopMode::OneShot => false,
                };
                if loop_active && v.loop_end > v.loop_start + 1 {
                    let span = (v.loop_end - v.loop_start) as f64;
                    if v.pos >= v.loop_end as f64 {
                        v.pos = v.loop_start as f64 + ((v.pos - v.loop_start as f64) % span);
                    }
                } else if v.pos >= (v.end_frame as f64) - 1.0 {
                    v.active = false;
                }
            }

            out_l[i] += if sum_l.is_finite() { sum_l } else { 0.0 };
            out_r[i] += if sum_r.is_finite() { sum_r } else { 0.0 };
        }

        for v in &self.voices {
            if v.active {
                active_count += 1;
            }
        }
        self.last_active_voices = active_count as f32;
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "active_voices" {
            Some(vec![self.last_active_voices])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        for v in &mut self.voices {
            *v = SfzVoice::empty();
        }
        self.rr_counters = [0; 128];
        self.age_counter = 0;
        self.last_active_voices = 0.0;
    }
}

#[cfg(test)]
mod sfz_security_tests {
    use super::*;

    #[test]
    fn sfz_preload_rejects_parent_traversal_and_absolute_paths() {
        let tmp = std::env::temp_dir().join(format!("sfz_sec_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);

        let doc_parent = parse_sfz("<region> sample=../../etc/passwd\n");
        let err = SamplePool::preload_document(&tmp, &doc_parent)
            .expect_err("parent traversal must fail");
        assert!(err.to_string().contains("escapes instrument directory"));

        let doc_abs = parse_sfz("<control> default_path=/etc\n<region> sample=passwd\n");
        let err_abs =
            SamplePool::preload_document(&tmp, &doc_abs).expect_err("absolute path must fail");
        assert!(err_abs.to_string().contains("escapes instrument directory"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sfz_define_billion_laughs_expansion_is_capped() {
        let mut bomb = String::new();
        for i in 0..24 {
            bomb.push_str(&format!(
                "#define $B{} $B{}$B{}$B{}$B{}\n",
                i,
                i + 1,
                i + 1,
                i + 1,
                i + 1
            ));
        }
        bomb.push_str("#define $B24 xxxxxxxxxxxxxxxx\n<region> sample=$B0.wav\n");
        let doc = parse_sfz(&bomb);
        assert!(
            doc.regions.is_empty(),
            "exponential #define bomb must abort under 1 MiB cap"
        );
    }
}
