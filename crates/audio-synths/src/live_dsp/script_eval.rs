//! Sandboxed Headless Live Runtime DSP Script Evaluator (`LiveDspSynth`).
//!
//! Lets agents invent custom polyphonic synthesizers at runtime by writing compact
//! FunDSP-style algebraic expressions (inspired by `lapis` / `fundsp`), with zero
//! GUI dependencies, bounded AST depth/node budgets, automatic `param("name", default)`
//! extraction into `InstrumentManifest`, DC blocking, and hard NaN/Inf safety!
//!
//! Example expressions:
//! - `(saw(freq) + 0.5 * sine(freq * 0.5)) >> moog(param("cutoff", 850) + env() * 2400, param("q", 0.55)) * env()`
//! - `let fm = sine(freq * param("ratio", 2.0)) * param("index", 240) * env(); sine(freq + fm) * env()`
//! - `(pulse(freq, 0.25) + 0.3 * pink()) >> lowpass(1400, 0.7) >> fold(param("drive", 2.2)) * env()`

use std::collections::BTreeMap;

use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, SeededRng, UniversalSynth,
    CANONICAL_SAMPLE_RATE,
};

use crate::primitives::{midi_note_to_hz, poly_blep, Dahdsr, DahdsrParams, DcBlocker, ZdfLadder};

const MAX_AST_NODES: usize = 128;
const MAX_AST_DEPTH: usize = 24;
const LIVE_DSP_VOICES: usize = 8;

/// Validated, compiled Live DSP expression AST.
#[derive(Debug, Clone)]
pub struct CompiledDspScript {
    pub source: String,
    pub bindings: Vec<(String, Expr)>,
    pub body: Expr,
    pub params: BTreeMap<String, f64>,
    node_count: usize,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Num(f64),
    Var(String),
    LocalSlot(usize),
    Param {
        name: String,
        default: f64,
    },
    UnaryNeg(Box<Expr>),
    BinOp {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Serial audio pipe `lhs >> rhs` (passes `lhs` as implicit `in` signal to filter/shaper `rhs`).
    Pipe {
        src: Box<Expr>,
        dst: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
        slot: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
}

/// Parse, validate, and compile a sandboxed algebraic DSP script.
pub fn compile_dsp_script(source: &str) -> anyhow::Result<CompiledDspScript> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        anyhow::bail!("live DSP script is empty");
    }
    if trimmed.len() > 4096 {
        anyhow::bail!("live DSP script exceeds 4096 byte safety limit");
    }
    let tokens = tokenize(trimmed)?;
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
        params: BTreeMap::new(),
        local_slots: BTreeMap::new(),
        node_count: 0,
        next_slot: 0,
    };
    let mut bindings = Vec::new();
    while parser.peek_is_ident("let") {
        parser.pos += 1;
        let name = parser.expect_ident()?;
        parser.expect_tok(&Tok::Eq)?;
        let expr = parser.parse_expr(0)?;
        parser.expect_tok(&Tok::Semi)?;
        let slot_idx = if let Some(&existing) = parser.local_slots.get(&name) {
            existing
        } else {
            let idx = parser.local_slots.len();
            parser.local_slots.insert(name.clone(), idx);
            idx
        };
        if slot_idx < bindings.len() {
            bindings[slot_idx] = (name, expr);
        } else {
            bindings.push((name, expr));
        }
    }
    let body = parser.parse_expr(0)?;
    if parser.pos < parser.tokens.len() && parser.tokens[parser.pos] == Tok::Semi {
        parser.pos += 1;
    }
    if parser.pos < parser.tokens.len() {
        anyhow::bail!(
            "unexpected token near end of DSP script: {:?}",
            parser.tokens[parser.pos]
        );
    }
    Ok(CompiledDspScript {
        source: trimmed.to_string(),
        bindings,
        body,
        params: parser.params,
        node_count: parser.node_count,
    })
}

impl CompiledDspScript {
    pub fn node_count(&self) -> usize {
        self.node_count
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Str(String),
    Plus,
    Minus,
    Star,
    Slash,
    Pipe, // >>
    LParen,
    RParen,
    Comma,
    Eq,
    Semi,
}

fn tokenize(s: &str) -> anyhow::Result<Vec<Tok>> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comments `// ...`
        if c == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        match c {
            '+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            '-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            '*' => {
                out.push(Tok::Star);
                i += 1;
            }
            '/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '=' => {
                out.push(Tok::Eq);
                i += 1;
            }
            ';' => {
                out.push(Tok::Semi);
                i += 1;
            }
            '>' if i + 1 < bytes.len() && bytes[i + 1] == b'>' => {
                out.push(Tok::Pipe);
                i += 2;
            }
            '"' | '\'' => {
                let quote = bytes[i];
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    anyhow::bail!("unterminated string literal in DSP script");
                }
                let text = std::str::from_utf8(&bytes[start..i])?.to_string();
                out.push(Tok::Str(text));
                i += 1;
            }
            '0'..='9' | '.' => {
                let start = i;
                while i < bytes.len() && ((bytes[i] as char).is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                let raw = std::str::from_utf8(&bytes[start..i])?;
                let val: f64 = raw
                    .parse()
                    .map_err(|_| anyhow::anyhow!("invalid number '{raw}' in DSP script"))?;
                if !val.is_finite() {
                    anyhow::bail!("non-finite numeric literal '{raw}' in DSP script");
                }
                out.push(Tok::Num(val));
            }
            _ if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < bytes.len()
                    && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_')
                {
                    i += 1;
                }
                let id = std::str::from_utf8(&bytes[start..i])?.to_string();
                out.push(Tok::Ident(id));
            }
            other => anyhow::bail!("unexpected character '{other}' in DSP script"),
        }
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [Tok],
    pos: usize,
    params: BTreeMap<String, f64>,
    local_slots: BTreeMap<String, usize>,
    node_count: usize,
    next_slot: usize,
}

impl<'a> Parser<'a> {
    fn bump_node(&mut self, depth: usize) -> anyhow::Result<()> {
        self.node_count += 1;
        if self.node_count > MAX_AST_NODES {
            anyhow::bail!("DSP script exceeds safety limit of {MAX_AST_NODES} AST nodes");
        }
        if depth > MAX_AST_DEPTH {
            anyhow::bail!("DSP script exceeds safety nesting depth of {MAX_AST_DEPTH}");
        }
        Ok(())
    }

    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn peek_is_ident(&self, kw: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if s == kw)
    }

    fn expect_ident(&mut self) -> anyhow::Result<String> {
        match self.tokens.get(self.pos).cloned() {
            Some(Tok::Ident(s)) => {
                self.pos += 1;
                Ok(s)
            }
            other => anyhow::bail!("expected identifier, got {other:?}"),
        }
    }

    fn expect_tok(&mut self, want: &Tok) -> anyhow::Result<()> {
        if self.tokens.get(self.pos) == Some(want) {
            self.pos += 1;
            Ok(())
        } else {
            anyhow::bail!("expected {want:?}, got {:?}", self.tokens.get(self.pos))
        }
    }

    fn parse_expr(&mut self, depth: usize) -> anyhow::Result<Expr> {
        self.parse_pipe(depth + 1)
    }

    fn parse_pipe(&mut self, depth: usize) -> anyhow::Result<Expr> {
        let mut lhs = self.parse_add_sub(depth + 1)?;
        while self.peek() == Some(&Tok::Pipe) {
            self.pos += 1;
            self.bump_node(depth)?;
            let rhs = self.parse_add_sub(depth + 1)?;
            lhs = Expr::Pipe {
                src: Box::new(lhs),
                dst: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add_sub(&mut self, depth: usize) -> anyhow::Result<Expr> {
        let mut lhs = self.parse_mul_div(depth + 1)?;
        while let Some(tok) = self.peek().cloned() {
            let op = match tok {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            self.bump_node(depth)?;
            let rhs = self.parse_mul_div(depth + 1)?;
            lhs = Expr::BinOp {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul_div(&mut self, depth: usize) -> anyhow::Result<Expr> {
        let mut lhs = self.parse_unary(depth + 1)?;
        while let Some(tok) = self.peek().cloned() {
            let op = match tok {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                _ => break,
            };
            self.pos += 1;
            self.bump_node(depth)?;
            let rhs = self.parse_unary(depth + 1)?;
            lhs = Expr::BinOp {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> anyhow::Result<Expr> {
        if self.peek() == Some(&Tok::Minus) {
            self.pos += 1;
            self.bump_node(depth)?;
            let inner = self.parse_unary(depth + 1)?;
            return Ok(Expr::UnaryNeg(Box::new(inner)));
        }
        self.parse_primary(depth + 1)
    }

    fn parse_primary(&mut self, depth: usize) -> anyhow::Result<Expr> {
        self.bump_node(depth)?;
        match self.tokens.get(self.pos).cloned() {
            Some(Tok::Num(v)) => {
                self.pos += 1;
                Ok(Expr::Num(v))
            }
            Some(Tok::LParen) => {
                self.pos += 1;
                let inner = self.parse_expr(depth + 1)?;
                self.expect_tok(&Tok::RParen)?;
                Ok(inner)
            }
            Some(Tok::Ident(name)) => {
                self.pos += 1;
                if self.peek() == Some(&Tok::LParen) {
                    self.pos += 1;
                    // Special-case `param("name", default)` for manifest discovery!
                    if name == "param" {
                        let pname = match self.tokens.get(self.pos).cloned() {
                            Some(Tok::Str(s)) | Some(Tok::Ident(s)) => {
                                self.pos += 1;
                                s
                            }
                            other => anyhow::bail!("param() expects name string, got {other:?}"),
                        };
                        let default_val = if self.peek() == Some(&Tok::Comma) {
                            self.pos += 1;
                            let def_expr = self.parse_expr(depth + 1)?;
                            eval_const(&def_expr).unwrap_or(0.5)
                        } else {
                            0.5
                        };
                        self.expect_tok(&Tok::RParen)?;
                        self.params.entry(pname.clone()).or_insert(default_val);
                        return Ok(Expr::Param {
                            name: pname,
                            default: default_val,
                        });
                    }

                    let mut args = Vec::new();
                    if self.peek() != Some(&Tok::RParen) {
                        loop {
                            args.push(self.parse_expr(depth + 1)?);
                            if self.peek() == Some(&Tok::Comma) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect_tok(&Tok::RParen)?;
                    let slot = self.next_slot;
                    self.next_slot += 1;
                    Ok(Expr::Call { name, args, slot })
                } else if let Some(&local_idx) = self.local_slots.get(&name) {
                    Ok(Expr::LocalSlot(local_idx))
                } else {
                    Ok(Expr::Var(name))
                }
            }
            other => anyhow::bail!("unexpected token in DSP script: {other:?}"),
        }
    }
}

fn eval_const(e: &Expr) -> Option<f64> {
    match e {
        Expr::Num(v) => Some(*v),
        Expr::UnaryNeg(x) => eval_const(x).map(|v| -v),
        _ => None,
    }
}

/// Per-call-site stateful DSP unit inside a single voice.
#[derive(Debug, Clone)]
struct UnitState {
    phase: f64,
    z1: f64,
    z2: f64,
    ladder: ZdfLadder,
    rng: SeededRng,
}

impl UnitState {
    fn new(seed: u64, sr: f64) -> Self {
        Self {
            phase: 0.0,
            z1: 0.0,
            z2: 0.0,
            ladder: ZdfLadder::new(sr),
            rng: SeededRng::new(seed),
        }
    }

    fn reset(&mut self, seed: u64) {
        self.phase = 0.0;
        self.z1 = 0.0;
        self.z2 = 0.0;
        self.ladder.reset();
        self.rng = SeededRng::new(seed);
    }
}

#[derive(Debug, Clone)]
struct LiveDspVoice {
    active_note: Option<u8>,
    note: u8,
    midi_pitch: f64,
    velocity: f32,
    gate: bool,
    age: u64,
    time_s: f64,
    env: Dahdsr,
    dc: DcBlocker,
    units: Vec<UnitState>,
    locals: Vec<f64>,
}

impl LiveDspVoice {
    fn new(num_slots: usize, num_locals: usize, seed: u64, sr: f64) -> Self {
        let units = (0..num_slots.max(1))
            .map(|i| UnitState::new(seed.wrapping_add((i as u64 + 1) * 0x517C_C1B7), sr))
            .collect();
        Self {
            active_note: None,
            note: 48,
            midi_pitch: 48.0,
            velocity: 0.0,
            gate: false,
            age: 0,
            time_s: 0.0,
            env: Dahdsr::new(),
            dc: DcBlocker::new(sr, 12.0),
            units,
            locals: vec![0.0; num_locals],
        }
    }

    fn reset(&mut self, seed: u64) {
        self.active_note = None;
        self.gate = false;
        self.time_s = 0.0;
        self.env.reset();
        self.dc.reset();
        for (i, u) in self.units.iter_mut().enumerate() {
            u.reset(seed.wrapping_add((i as u64 + 1) * 0x517C_C1B7));
        }
    }
}

/// Polyphonic sandboxed Live Runtime DSP synthesizer implementing `UniversalSynth`.
pub struct LiveDspSynth {
    script: CompiledDspScript,
    params: BTreeMap<String, f64>,
    env_params: DahdsrParams,
    voices: Vec<LiveDspVoice>,
    age_counter: u64,
    base_seed: u64,
}

impl LiveDspSynth {
    pub fn compile(
        source: &str,
        initial_params: &BTreeMap<String, f64>,
        seed: u64,
    ) -> anyhow::Result<Self> {
        let script = compile_dsp_script(source)?;
        let mut params = script.params.clone();
        for (k, &v) in initial_params {
            if v.is_finite() {
                params.insert(k.clone(), v);
            }
        }
        let sr = f64::from(CANONICAL_SAMPLE_RATE);
        let num_slots = max_slot(&script).saturating_add(1);
        let num_locals = script.bindings.len();
        let voices = (0..LIVE_DSP_VOICES)
            .map(|i| {
                LiveDspVoice::new(
                    num_slots,
                    num_locals,
                    seed.wrapping_add((i as u64 + 1) * 7919),
                    sr,
                )
            })
            .collect();
        Ok(Self {
            script,
            params,
            env_params: DahdsrParams::default(),
            voices,
            age_counter: 0,
            base_seed: seed,
        })
    }

    pub fn script_source(&self) -> &str {
        &self.script.source
    }
}

fn max_slot(s: &CompiledDspScript) -> usize {
    fn walk(e: &Expr) -> usize {
        match e {
            Expr::Call { args, slot, .. } => args.iter().map(walk).fold(*slot, usize::max),
            Expr::UnaryNeg(x) => walk(x),
            Expr::BinOp { lhs, rhs, .. } => walk(lhs).max(walk(rhs)),
            Expr::Pipe { src, dst } => walk(src).max(walk(dst)),
            _ => 0,
        }
    }
    let mut m = walk(&s.body);
    for (_, ex) in &s.bindings {
        m = m.max(walk(ex));
    }
    m
}

impl UniversalSynth for LiveDspSynth {
    fn manifest(&self) -> InstrumentManifest {
        let mut controls: Vec<ControlSpec> = self
            .params
            .iter()
            .map(|(name, &val)| ControlSpec {
                id: name.clone(),
                label: name.clone(),
                group: "live_dsp".into(),
                default: ControlValue::Float { value: val },
                min: None,
                max: None,
                unit: None,
                variants: Vec::new(),
            })
            .collect();
        controls.push(ControlSpec {
            id: "attack_s".into(),
            label: "Env Attack".into(),
            group: "env".into(),
            default: ControlValue::Float {
                value: self.env_params.attack_s,
            },
            min: Some(0.001),
            max: Some(4.0),
            unit: Some("s".into()),
            variants: Vec::new(),
        });
        controls.push(ControlSpec {
            id: "decay_s".into(),
            label: "Env Decay".into(),
            group: "env".into(),
            default: ControlValue::Float {
                value: self.env_params.decay_s,
            },
            min: Some(0.005),
            max: Some(6.0),
            unit: Some("s".into()),
            variants: Vec::new(),
        });
        controls.push(ControlSpec {
            id: "sustain".into(),
            label: "Env Sustain".into(),
            group: "env".into(),
            default: ControlValue::Float {
                value: self.env_params.sustain,
            },
            min: Some(0.0),
            max: Some(1.0),
            unit: None,
            variants: Vec::new(),
        });
        controls.push(ControlSpec {
            id: "release_s".into(),
            label: "Env Release".into(),
            group: "env".into(),
            default: ControlValue::Float {
                value: self.env_params.release_s,
            },
            min: Some(0.005),
            max: Some(6.0),
            unit: Some("s".into()),
            variants: Vec::new(),
        });

        InstrumentManifest {
            id: "live_dsp".into(),
            display_name: "Live Runtime DSP Script".into(),
            category: "live_dsp".into(),
            max_polyphony: LIVE_DSP_VOICES as u8,
            controls,
            macros: Vec::new(),
            probes: vec![ProbeSpec {
                id: "voice_env".into(),
                label: "Peak Voice Envelope".into(),
                unit: "norm".into(),
                channels: 1,
            }],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, seed: u64) {
        self.note_on_microtonal(note, f64::from(note), velocity, seed);
    }

    fn note_on_microtonal(&mut self, note: u8, midi_pitch: f64, velocity: f32, seed: u64) {
        self.age_counter = self.age_counter.wrapping_add(1);
        let idx = self
            .voices
            .iter()
            .position(|v| !v.env.is_active())
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let v = &mut self.voices[idx];
        v.reset(seed ^ self.base_seed);
        v.active_note = Some(note);
        v.note = note;
        v.midi_pitch = if midi_pitch.is_finite() {
            midi_pitch.clamp(0.0, 127.0)
        } else {
            f64::from(note)
        };
        v.velocity = velocity.clamp(0.0, 1.0);
        v.gate = true;
        v.age = self.age_counter;
        v.env.trigger(velocity, 0.5, &self.env_params);
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active_note == Some(note) {
                v.gate = false;
                v.env.release();
                v.active_note = None;
            }
        }
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        if !v.is_finite() {
            return false;
        }
        match param_id {
            "attack_s" => {
                self.env_params.attack_s = v.clamp(0.001, 4.0);
                true
            }
            "decay_s" => {
                self.env_params.decay_s = v.clamp(0.005, 6.0);
                true
            }
            "sustain" => {
                self.env_params.sustain = v.clamp(0.0, 1.0);
                true
            }
            "release_s" => {
                self.env_params.release_s = v.clamp(0.005, 6.0);
                true
            }
            other => {
                self.params.insert(other.to_string(), v);
                true
            }
        }
    }

    fn process_block(&mut self, sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let sr = f64::from(sample_rate.max(8_000));
        let dt = 1.0 / sr;
        let frames = out_l.len().min(out_r.len());

        for i in 0..frames {
            let mut sum = 0.0f64;
            for v in &mut self.voices {
                if !v.env.is_active() {
                    continue;
                }
                let env_val = v.env.tick(&self.env_params, sr);
                let freq = midi_note_to_hz(v.midi_pitch);
                v.locals.fill(0.0);
                for (slot_idx, (_name, ex)) in self.script.bindings.iter().enumerate() {
                    let val = eval_expr(
                        ex,
                        0.0,
                        freq,
                        v.midi_pitch,
                        f64::from(v.velocity),
                        env_val,
                        v.time_s,
                        if v.gate { 1.0 } else { 0.0 },
                        sr,
                        &self.params,
                        &v.locals,
                        &mut v.units,
                    );
                    if slot_idx < v.locals.len() {
                        v.locals[slot_idx] = if val.is_finite() { val } else { 0.0 };
                    }
                }
                let raw = eval_expr(
                    &self.script.body,
                    0.0,
                    freq,
                    v.midi_pitch,
                    f64::from(v.velocity),
                    env_val,
                    v.time_s,
                    if v.gate { 1.0 } else { 0.0 },
                    sr,
                    &self.params,
                    &v.locals,
                    &mut v.units,
                );
                v.time_s += dt;
                let safe = if raw.is_finite() {
                    raw.clamp(-8.0, 8.0)
                } else {
                    0.0
                };
                let cleaned = v.dc.tick(safe);
                sum += (cleaned * 0.55).tanh();
            }
            let out = (sum * 0.75).tanh() as f32;
            out_l[i] += out;
            out_r[i] += out;
        }
    }

    fn read_probe(&self, probe_id: &str) -> Option<Vec<f32>> {
        if probe_id == "voice_env" {
            let peak = self
                .voices
                .iter()
                .map(|v| v.env.level() as f32)
                .fold(0.0f32, f32::max);
            Some(vec![peak])
        } else {
            None
        }
    }

    fn reset(&mut self) {
        self.age_counter = 0;
        for (i, v) in self.voices.iter_mut().enumerate() {
            v.reset(self.base_seed.wrapping_add((i as u64 + 1) * 7919));
        }
    }
}

#[inline(always)]
fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

#[inline(always)]
fn safe_clamp(x: f64, lo: f64, hi: f64) -> f64 {
    let xv = finite_or(x, 0.0);
    let lv = finite_or(lo, -1.0);
    let hv = finite_or(hi, 1.0);
    let (a, b) = if lv <= hv { (lv, hv) } else { (hv, lv) };
    xv.clamp(a, b)
}

#[allow(clippy::too_many_arguments)]
fn eval_expr(
    e: &Expr,
    pipe_in: f64,
    freq: f64,
    note: f64,
    vel: f64,
    env: f64,
    time_s: f64,
    gate: f64,
    sr: f64,
    params: &BTreeMap<String, f64>,
    locals: &[f64],
    units: &mut [UnitState],
) -> f64 {
    match e {
        Expr::Num(v) => finite_or(*v, 0.0),
        Expr::LocalSlot(idx) => locals.get(*idx).copied().unwrap_or(0.0),
        Expr::Var(name) => match name.as_str() {
            "in" | "x" => pipe_in,
            "freq" | "f" => freq,
            "note" => note,
            "vel" | "velocity" => vel,
            "env" => env,
            "t" | "time" => time_s,
            "gate" => gate,
            "pi" => std::f64::consts::PI,
            other => params
                .get(other)
                .copied()
                .map(|v| finite_or(v, 0.0))
                .unwrap_or(0.0),
        },
        Expr::Param { name, default } => params
            .get(name)
            .copied()
            .map(|v| finite_or(v, *default))
            .unwrap_or_else(|| finite_or(*default, 0.0)),
        Expr::UnaryNeg(inner) => -eval_expr(
            inner, pipe_in, freq, note, vel, env, time_s, gate, sr, params, locals, units,
        ),
        Expr::BinOp { op, lhs, rhs } => {
            let a = eval_expr(
                lhs, pipe_in, freq, note, vel, env, time_s, gate, sr, params, locals, units,
            );
            let b = eval_expr(
                rhs, pipe_in, freq, note, vel, env, time_s, gate, sr, params, locals, units,
            );
            match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => {
                    if b.abs() < 1e-9 {
                        0.0
                    } else {
                        a / b
                    }
                }
            }
        }
        Expr::Pipe { src, dst } => {
            let sig = eval_expr(
                src, pipe_in, freq, note, vel, env, time_s, gate, sr, params, locals, units,
            );
            eval_expr(
                dst, sig, freq, note, vel, env, time_s, gate, sr, params, locals, units,
            )
        }
        Expr::Call { name, args, slot } => {
            let mut av = [0.0f64; 4];
            let argc = args.len().min(4);
            for k in 0..argc {
                let raw_arg = eval_expr(
                    &args[k], pipe_in, freq, note, vel, env, time_s, gate, sr, params, locals,
                    units,
                );
                av[k] = finite_or(raw_arg, 0.0);
            }
            let pipe_in = finite_or(pipe_in, 0.0);
            let u = &mut units[*slot % units.len()];
            match name.as_str() {
                "sine" | "sin_osc" => {
                    let hz = if argc >= 1 { av[0] } else { freq };
                    let dt = safe_clamp(hz, 0.01, sr * 0.45) / sr;
                    u.phase = (u.phase + dt).rem_euclid(1.0);
                    (2.0 * std::f64::consts::PI * u.phase).sin()
                }
                "saw" => {
                    let hz = if argc >= 1 { av[0] } else { freq };
                    let dt = safe_clamp(hz, 0.01, sr * 0.45) / sr;
                    u.phase = (u.phase + dt).rem_euclid(1.0);
                    (2.0 * u.phase - 1.0) - poly_blep(u.phase, dt)
                }
                "square" | "sqr" => {
                    let hz = if argc >= 1 { av[0] } else { freq };
                    let dt = safe_clamp(hz, 0.01, sr * 0.45) / sr;
                    u.phase = (u.phase + dt).rem_euclid(1.0);
                    let mut s = if u.phase < 0.5 { 1.0 } else { -1.0 };
                    s += poly_blep(u.phase, dt);
                    s -= poly_blep((u.phase + 0.5).rem_euclid(1.0), dt);
                    s
                }
                "pulse" => {
                    let hz = if argc >= 1 { av[0] } else { freq };
                    let pw = safe_clamp(if argc >= 2 { av[1] } else { 0.5 }, 0.05, 0.95);
                    let dt = safe_clamp(hz, 0.01, sr * 0.45) / sr;
                    u.phase = (u.phase + dt).rem_euclid(1.0);
                    let mut s = if u.phase < pw { 1.0 } else { -1.0 };
                    s += poly_blep(u.phase, dt);
                    s -= poly_blep((u.phase - pw + 1.0).rem_euclid(1.0), dt);
                    s - (2.0 * pw - 1.0)
                }
                "tri" | "triangle" => {
                    let hz = if argc >= 1 { av[0] } else { freq };
                    let dt = safe_clamp(hz, 0.01, sr * 0.45) / sr;
                    u.phase = (u.phase + dt).rem_euclid(1.0);
                    if u.phase < 0.5 {
                        4.0 * u.phase - 1.0
                    } else {
                        3.0 - 4.0 * u.phase
                    }
                }
                "noise" | "white" => f64::from(u.rng.next_bipolar()),
                "pink" => {
                    let w = f64::from(u.rng.next_bipolar());
                    u.z1 = finite_or(0.96 * u.z1 + 0.04 * w, 0.0);
                    safe_clamp(u.z1 * 3.2, -1.0, 1.0)
                }
                "lfo" => {
                    let hz = if argc >= 1 { av[0] } else { 2.0 };
                    let dt = safe_clamp(hz, 0.01, 200.0) / sr;
                    u.phase = (u.phase + dt).rem_euclid(1.0);
                    (2.0 * std::f64::consts::PI * u.phase).sin()
                }
                "env" => env,
                "moog" | "ladder" => {
                    let fc = if argc >= 1 { av[0] } else { 1200.0 };
                    let q = if argc >= 2 { av[1] } else { 0.35 };
                    u.ladder.fs_oversampled = sr;
                    u.ladder.cutoff_hz = safe_clamp(fc, 20.0, sr * 0.42);
                    u.ladder.resonance = safe_clamp(q, 0.0, 0.98);
                    u.ladder.tick(pipe_in)
                }
                "lowpass" | "lp" => {
                    let fc = safe_clamp(if argc >= 1 { av[0] } else { 1500.0 }, 20.0, sr * 0.42);
                    let q = safe_clamp(if argc >= 2 { av[1] } else { 0.707 }, 0.3, 12.0);
                    svf_tick(pipe_in, fc, q, sr, &mut u.z1, &mut u.z2, 0)
                }
                "highpass" | "hp" => {
                    let fc = safe_clamp(if argc >= 1 { av[0] } else { 200.0 }, 20.0, sr * 0.42);
                    let q = safe_clamp(if argc >= 2 { av[1] } else { 0.707 }, 0.3, 12.0);
                    svf_tick(pipe_in, fc, q, sr, &mut u.z1, &mut u.z2, 1)
                }
                "bandpass" | "bp" => {
                    let fc = safe_clamp(if argc >= 1 { av[0] } else { 900.0 }, 20.0, sr * 0.42);
                    let q = safe_clamp(if argc >= 2 { av[1] } else { 1.2 }, 0.3, 12.0);
                    svf_tick(pipe_in, fc, q, sr, &mut u.z1, &mut u.z2, 2)
                }
                "tanh" | "softclip" => {
                    let x = if argc >= 1 { av[0] } else { pipe_in };
                    let drive = if argc >= 2 { av[1] } else { 1.0 };
                    finite_or((x * drive).tanh(), 0.0)
                }
                "fold" | "wavefold" => {
                    let (x, amt) = if argc >= 2 {
                        (av[0], av[1])
                    } else if argc == 1 {
                        (pipe_in, av[0])
                    } else {
                        (pipe_in, 2.0)
                    };
                    finite_or(
                        (x * safe_clamp(amt, 0.2, 12.0) * std::f64::consts::FRAC_PI_2).sin(),
                        0.0,
                    )
                }
                "sin" => finite_or((if argc >= 1 { av[0] } else { pipe_in }).sin(), 0.0),
                "cos" => finite_or((if argc >= 1 { av[0] } else { pipe_in }).cos(), 0.0),
                "abs" => finite_or((if argc >= 1 { av[0] } else { pipe_in }).abs(), 0.0),
                "clamp" => {
                    let x = if argc >= 1 { av[0] } else { pipe_in };
                    let lo = if argc >= 2 { av[1] } else { -1.0 };
                    let hi = if argc >= 3 { av[2] } else { 1.0 };
                    safe_clamp(x, lo, hi)
                }
                _ => pipe_in,
            }
        }
    }
}

/// Cytomic ZDF State-Variable Filter (0=LP, 1=HP, 2=BP) with NaN/denormal state flushing.
#[inline(always)]
fn svf_tick(x: f64, fc: f64, q: f64, sr: f64, ic1eq: &mut f64, ic2eq: &mut f64, mode: u8) -> f64 {
    let x = finite_or(x, 0.0);
    let g = (std::f64::consts::PI * safe_clamp(fc, 16.0, sr * 0.45) / sr).tan();
    let k = 1.0 / safe_clamp(q, 0.3, 24.0);
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    let v3 = x - *ic2eq;
    let v1 = a1 * *ic1eq + a2 * v3;
    let v2 = *ic2eq + a2 * *ic1eq + a3 * v3;
    let next1 = 2.0 * v1 - *ic1eq;
    let next2 = 2.0 * v2 - *ic2eq;
    *ic1eq = if next1.is_finite() && next1.abs() >= 1e-24 {
        next1
    } else {
        0.0
    };
    *ic2eq = if next2.is_finite() && next2.abs() >= 1e-24 {
        next2
    } else {
        0.0
    };
    let out = match mode {
        0 => v2,
        1 => x - k * v1 - v2,
        _ => v1,
    };
    finite_or(out, 0.0)
}
