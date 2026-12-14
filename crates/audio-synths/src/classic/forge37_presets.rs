//! 30 curated brand-free starter presets + semantic metadata for `Forge-37`,
//! plus smooth preset morphing (`morph_forge37_presets`).

use serde::{Deserialize, Serialize};

use crate::classic::forge37::Forge37Params;
use crate::primitives::{GlideMode, LfoWave, VoiceMode};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Forge37PresetInfo {
    pub id: String,
    pub category: String,
    pub description: String,
}

/// List all 30 built-in `Forge-37` presets with semantic character tags.
pub fn list_forge37_presets() -> Vec<Forge37PresetInfo> {
    PRESET_CATALOG
        .iter()
        .map(|&(id, cat, desc)| Forge37PresetInfo {
            id: id.into(),
            category: cat.into(),
            description: desc.into(),
        })
        .collect()
}

/// Morph smoothly between any two named `Forge-37` presets (`alpha` in `0.0..=1.0`).
pub fn morph_forge37_presets(a: &str, b: &str, alpha: f64) -> Option<Forge37Params> {
    let pa = get_forge37_preset(a)?;
    let pb = get_forge37_preset(b)?;
    Some(Forge37Params::morph(&pa, &pb, alpha))
}

const PRESET_CATALOG: &[(&str, &str, &str)] = &[
    (
        "init_analog",
        "bass",
        "Clean dual-saw baseline with gentle ladder warmth",
    ),
    (
        "sub_feedback_growl",
        "bass",
        "Heavy sub-osc + feedback loop + Multidrive club bass",
    ),
    (
        "squelchy_acid_bass",
        "bass",
        "High-resonance 18 dB/oct snapping acid bassline",
    ),
    (
        "punchy_reese_bass",
        "bass",
        "Beat-frequency detuned dual-saw rolling Reese",
    ),
    (
        "deep_warehouse_sub",
        "bass",
        "Pure triangle + sub-osc low-pass warehouse sub",
    ),
    (
        "rubber_pluck_bass",
        "bass",
        "Tight short-decay snappy electro bass pluck",
    ),
    (
        "industrial_overdrive",
        "bass",
        "Maxed mixer drive + ADAA asymmetric diode growl",
    ),
    (
        "minimal_dub_sub",
        "bass",
        "Warm 12 dB/oct dub techno sub with gentle drift",
    ),
    (
        "electro_pwm_bass",
        "bass",
        "Audio-rate LFO2 pulse-width modulated bass",
    ),
    (
        "acid_glide_303",
        "bass",
        "Exponential legato glide + snappy resonant squelch",
    ),
    (
        "duo_fifth_lead",
        "lead",
        "Duo paraphonic fifths intermodulating inside ladder saturation",
    ),
    (
        "hard_sync_screamer",
        "lead",
        "Osc 2 hard-sync sweep driven by Filter EG",
    ),
    (
        "berlin_saw_lead",
        "lead",
        "Detuned dual-saw dark club lead with slow vibrato",
    ),
    (
        "silk_glide_lead",
        "lead",
        "Smooth const-time portamento triangle-saw solo lead",
    ),
    (
        "metallic_fm_lead",
        "lead",
        "Audio-rate 180 Hz LFO1 filter FM metallic lead",
    ),
    (
        "vapor_square_lead",
        "lead",
        "Nostalgic hollow square lead with gentle thermal drift",
    ),
    (
        "cyber_sync_ripper",
        "lead",
        "Aggressive +12st hard-sync + Multidrive cyberpunk lead",
    ),
    (
        "hypnotic_arp_pluck",
        "pluck",
        "Crisp 24 dB/oct resonant trance/techno arpeggio pluck",
    ),
    (
        "glass_triangle_bell",
        "pluck",
        "Pure triangle + high-Q 12 dB/oct resonant shimmer",
    ),
    (
        "nordic_crystalline",
        "pluck",
        "Delicate high-cutoff harmonic pluck tailored for Castor",
    ),
    (
        "dark_chord_stab",
        "poly",
        "4-voice polyphonic detuned saw techno chord stab",
    ),
    (
        "warm_analog_pad",
        "poly",
        "8-voice lush slow-attack 12 dB/oct pad with drift",
    ),
    (
        "brass_swell_poly",
        "poly",
        "Classic 6-pole/24 dB swelling analog brass poly",
    ),
    (
        "lofi_tape_keys",
        "poly",
        "Drifting 12 dB/oct warm poly keys with subtle noise",
    ),
    (
        "dub_techno_chord",
        "poly",
        "Short resonant 18 dB/oct minor chord stab",
    ),
    (
        "cyber_poly_strings",
        "poly",
        "Bright PWM polyphonic string ensemble",
    ),
    (
        "analog_kick_zdf",
        "perc",
        "Self-oscillating 24 dB ladder pitched analog kick",
    ),
    (
        "laser_zap_fx",
        "fx",
        "Rapid filter-EG self-oscillation retro sci-fi zap",
    ),
    (
        "chaos_drone_fm",
        "fx",
        "Audio-rate 420 Hz filter FM + looping EG dark drone",
    ),
    (
        "wind_noise_riser",
        "fx",
        "Pink noise swept through resonant 24 dB ladder",
    ),
];

/// Retrieve any of the 30 curated starter presets by name.
pub fn get_forge37_preset(name: &str) -> Option<Forge37Params> {
    let mut p = Forge37Params::default();
    match name.trim().to_ascii_lowercase().as_str() {
        "init_analog" => {}
        "sub_feedback_growl" => {
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.66;
            p.osc2_beat_hz = 0.9;
            p.sub_level = 0.85;
            p.mixer_drive = 0.78;
            p.feedback = 0.62;
            p.cutoff_hz = 380.0;
            p.resonance = 0.32;
            p.bass_comp = 0.45;
            p.filter_env_amt = 0.55;
            p.multidrive = 0.52;
            p.f_decay_s = 0.24;
        }
        "squelchy_acid_bass" => {
            p.osc1_shape = 0.33;
            p.osc2_level = 0.0;
            p.sub_level = 0.15;
            p.slope_poles = 3;
            p.cutoff_hz = 260.0;
            p.resonance = 0.82;
            p.filter_env_amt = 0.78;
            p.f_attack_s = 0.002;
            p.f_decay_s = 0.16;
            p.f_sustain = 0.08;
            p.multidrive = 0.48;
            p.glide_time_s = 0.045;
        }
        "punchy_reese_bass" => {
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.33;
            p.osc1_level = 0.75;
            p.osc2_level = 0.75;
            p.osc2_beat_hz = 1.85;
            p.sub_level = 0.5;
            p.cutoff_hz = 640.0;
            p.resonance = 0.22;
            p.mixer_drive = 0.68;
            p.multidrive = 0.35;
            p.a_sustain = 0.9;
        }
        "deep_warehouse_sub" => {
            p.osc1_shape = 0.0;
            p.osc2_level = 0.0;
            p.sub_level = 0.65;
            p.cutoff_hz = 210.0;
            p.resonance = 0.12;
            p.bass_comp = 0.45;
            p.filter_env_amt = 0.18;
            p.multidrive = 0.1;
            p.a_attack_s = 0.005;
            p.a_release_s = 0.22;
        }
        "rubber_pluck_bass" => {
            p.osc1_shape = 0.55;
            p.osc2_shape = 0.33;
            p.osc2_detune_st = -12.0;
            p.cutoff_hz = 180.0;
            p.resonance = 0.48;
            p.filter_env_amt = 0.72;
            p.f_decay_s = 0.11;
            p.f_sustain = 0.02;
            p.a_decay_s = 0.18;
            p.a_sustain = 0.15;
        }
        "industrial_overdrive" => {
            p.osc1_shape = 0.66;
            p.osc2_shape = 0.35;
            p.osc2_detune_st = 7.0;
            p.mixer_drive = 0.96;
            p.feedback = 0.82;
            p.multidrive = 0.92;
            p.cutoff_hz = 950.0;
            p.resonance = 0.45;
        }
        "minimal_dub_sub" => {
            p.osc1_shape = 0.12;
            p.osc2_level = 0.2;
            p.slope_poles = 2;
            p.cutoff_hz = 280.0;
            p.resonance = 0.28;
            p.analog_drift = 0.35;
            p.filter_env_amt = 0.25;
            p.f_decay_s = 0.35;
        }
        "electro_pwm_bass" => {
            p.osc1_shape = 0.78;
            p.osc2_shape = 0.72;
            p.lfo2_rate_hz = 2.8;
            p.lfo2_shape_amt = 0.18;
            p.cutoff_hz = 880.0;
            p.resonance = 0.36;
            p.multidrive = 0.28;
        }
        "acid_glide_303" => {
            p.osc1_shape = 0.33;
            p.osc2_level = 0.0;
            p.sub_level = 0.0;
            p.slope_poles = 3;
            p.cutoff_hz = 310.0;
            p.resonance = 0.86;
            p.filter_env_amt = 0.82;
            p.f_decay_s = 0.14;
            p.f_sustain = 0.04;
            p.glide_time_s = 0.085;
            p.glide_mode = GlideMode::Exponential;
            p.glide_legato_only = true;
            p.multidrive = 0.55;
        }
        "duo_fifth_lead" => {
            p.voice_mode = VoiceMode::DuoParaphonic;
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.62;
            p.osc1_level = 0.68;
            p.osc2_level = 0.68;
            p.sub_level = 0.15;
            p.mixer_drive = 0.65;
            p.cutoff_hz = 1_800.0;
            p.resonance = 0.34;
            p.multidrive = 0.32;
            p.lfo1_rate_hz = 5.2;
            p.lfo1_pitch_amt = 0.18;
        }
        "hard_sync_screamer" => {
            p.osc1_shape = 0.33;
            p.osc1_level = 0.25;
            p.osc2_shape = 0.33;
            p.osc2_level = 0.85;
            p.osc2_detune_st = 7.0;
            p.hard_sync = true;
            p.cutoff_hz = 2_800.0;
            p.resonance = 0.42;
            p.multidrive = 0.58;
            p.lfo1_rate_hz = 4.5;
            p.lfo1_pitch_amt = 0.25;
        }
        "berlin_saw_lead" => {
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.33;
            p.osc2_detune_st = 0.12;
            p.osc2_beat_hz = 0.6;
            p.cutoff_hz = 1_500.0;
            p.resonance = 0.38;
            p.feedback = 0.25;
            p.multidrive = 0.28;
            p.lfo1_rate_hz = 4.8;
            p.lfo1_pitch_amt = 0.15;
        }
        "silk_glide_lead" => {
            p.osc1_shape = 0.18;
            p.osc2_shape = 0.33;
            p.glide_time_s = 0.12;
            p.glide_mode = GlideMode::ConstTime;
            p.cutoff_hz = 1_900.0;
            p.resonance = 0.2;
            p.a_attack_s = 0.025;
            p.a_release_s = 0.25;
        }
        "metallic_fm_lead" => {
            p.osc1_shape = 0.25;
            p.osc2_level = 0.3;
            p.cutoff_hz = 1_100.0;
            p.resonance = 0.58;
            p.lfo1_rate_hz = 180.0;
            p.lfo1_filter_amt = 1.4;
            p.multidrive = 0.42;
        }
        "vapor_square_lead" => {
            p.osc1_shape = 0.66;
            p.osc2_shape = 0.66;
            p.osc2_detune_st = 0.08;
            p.analog_drift = 0.55;
            p.slope_poles = 2;
            p.cutoff_hz = 1_650.0;
            p.resonance = 0.24;
            p.noise_level = 0.04;
        }
        "cyber_sync_ripper" => {
            p.osc1_level = 0.2;
            p.osc2_level = 0.9;
            p.osc2_detune_st = 12.0;
            p.hard_sync = true;
            p.mixer_drive = 0.85;
            p.feedback = 0.45;
            p.multidrive = 0.78;
            p.cutoff_hz = 3_400.0;
            p.resonance = 0.52;
        }
        "hypnotic_arp_pluck" => {
            p.osc1_shape = 0.38;
            p.osc2_shape = 0.66;
            p.osc2_detune_st = 12.0;
            p.osc2_level = 0.35;
            p.cutoff_hz = 320.0;
            p.resonance = 0.44;
            p.filter_env_amt = 0.72;
            p.f_attack_s = 0.002;
            p.f_decay_s = 0.14;
            p.f_sustain = 0.05;
            p.a_decay_s = 0.18;
            p.a_sustain = 0.12;
        }
        "glass_triangle_bell" => {
            p.voice_mode = VoiceMode::Poly4;
            p.osc1_shape = 0.0;
            p.osc2_shape = 0.0;
            p.osc2_detune_st = 19.0; // octave + fifth
            p.osc2_level = 0.4;
            p.sub_level = 0.0;
            p.slope_poles = 2;
            p.cutoff_hz = 2_400.0;
            p.resonance = 0.62;
            p.kb_track = 1.0;
            p.a_decay_s = 0.65;
            p.a_sustain = 0.0;
            p.a_release_s = 0.55;
        }
        "nordic_crystalline" => {
            p.voice_mode = VoiceMode::Poly8;
            p.osc1_shape = 0.1;
            p.osc2_shape = 0.72;
            p.osc2_detune_st = 12.0;
            p.osc2_level = 0.32;
            p.sub_level = 0.0;
            p.slope_poles = 2;
            p.cutoff_hz = 3_200.0;
            p.resonance = 0.35;
            p.kb_track = 0.85;
            p.f_decay_s = 0.45;
            p.f_sustain = 0.18;
            p.a_attack_s = 0.012;
            p.a_decay_s = 0.55;
            p.a_sustain = 0.25;
            p.a_release_s = 0.65;
        }
        "dark_chord_stab" => {
            p.voice_mode = VoiceMode::Poly4;
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.45;
            p.osc2_detune_st = 0.1;
            p.sub_level = 0.0;
            p.cutoff_hz = 340.0;
            p.resonance = 0.38;
            p.filter_env_amt = 0.68;
            p.f_decay_s = 0.16;
            p.f_sustain = 0.08;
            p.a_decay_s = 0.22;
            p.a_sustain = 0.1;
            p.a_release_s = 0.18;
            p.multidrive = 0.35;
        }
        "warm_analog_pad" => {
            p.voice_mode = VoiceMode::Poly8;
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.55;
            p.osc2_detune_st = 0.09;
            p.osc2_beat_hz = 0.35;
            p.sub_level = 0.0;
            p.slope_poles = 2;
            p.cutoff_hz = 980.0;
            p.resonance = 0.2;
            p.analog_drift = 0.45;
            p.f_attack_s = 0.55;
            p.f_decay_s = 1.2;
            p.f_sustain = 0.55;
            p.a_attack_s = 0.45;
            p.a_sustain = 0.85;
            p.a_release_s = 0.85;
            p.lfo2_rate_hz = 0.25;
            p.lfo2_filter_amt = 0.45;
        }
        "brass_swell_poly" => {
            p.voice_mode = VoiceMode::Poly8;
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.33;
            p.osc2_detune_st = 0.07;
            p.sub_level = 0.0;
            p.cutoff_hz = 480.0;
            p.resonance = 0.26;
            p.filter_env_amt = 0.65;
            p.f_attack_s = 0.14;
            p.f_decay_s = 0.5;
            p.f_sustain = 0.55;
            p.a_attack_s = 0.09;
            p.a_release_s = 0.32;
        }
        "lofi_tape_keys" => {
            p.voice_mode = VoiceMode::Poly4;
            p.osc1_shape = 0.22;
            p.osc2_shape = 0.62;
            p.osc2_level = 0.28;
            p.sub_level = 0.0;
            p.noise_level = 0.05;
            p.analog_drift = 0.72;
            p.slope_poles = 2;
            p.cutoff_hz = 1_150.0;
            p.resonance = 0.18;
            p.lfo1_rate_hz = 0.9;
            p.lfo1_pitch_amt = 0.14;
            p.a_decay_s = 0.45;
            p.a_sustain = 0.35;
        }
        "dub_techno_chord" => {
            p.voice_mode = VoiceMode::Poly4;
            p.osc1_shape = 0.33;
            p.osc2_shape = 0.66;
            p.sub_level = 0.0;
            p.slope_poles = 3;
            p.cutoff_hz = 290.0;
            p.resonance = 0.56;
            p.filter_env_amt = 0.62;
            p.f_decay_s = 0.12;
            p.f_sustain = 0.04;
            p.a_decay_s = 0.15;
            p.a_sustain = 0.0;
            p.a_release_s = 0.12;
        }
        "cyber_poly_strings" => {
            p.voice_mode = VoiceMode::Poly8;
            p.osc1_shape = 0.75;
            p.osc2_shape = 0.78;
            p.osc2_detune_st = 0.11;
            p.sub_level = 0.0;
            p.slope_poles = 2;
            p.cutoff_hz = 2_800.0;
            p.lfo2_rate_hz = 1.4;
            p.lfo2_shape_amt = 0.16;
            p.a_attack_s = 0.28;
            p.a_release_s = 0.55;
        }
        "analog_kick_zdf" => {
            p.osc1_level = 0.0;
            p.osc2_level = 0.0;
            p.sub_level = 0.0;
            p.noise_level = 0.02;
            p.cutoff_hz = 52.0;
            p.resonance = 1.01;
            p.kb_track = 0.0;
            p.filter_env_amt = 0.72;
            p.f_attack_s = 0.001;
            p.f_decay_s = 0.065;
            p.f_sustain = 0.0;
            p.a_attack_s = 0.001;
            p.a_decay_s = 0.28;
            p.a_sustain = 0.0;
            p.multidrive = 0.35;
        }
        "laser_zap_fx" => {
            p.osc1_level = 0.0;
            p.osc2_level = 0.0;
            p.sub_level = 0.0;
            p.cutoff_hz = 180.0;
            p.resonance = 1.02;
            p.filter_env_amt = 0.95;
            p.f_attack_s = 0.001;
            p.f_decay_s = 0.18;
            p.f_sustain = 0.0;
            p.a_decay_s = 0.22;
            p.a_sustain = 0.0;
        }
        "chaos_drone_fm" => {
            p.osc1_shape = 0.45;
            p.osc2_shape = 0.82;
            p.osc2_detune_st = 6.0;
            p.feedback = 0.78;
            p.multidrive = 0.68;
            p.cutoff_hz = 620.0;
            p.resonance = 0.88;
            p.lfo1_rate_hz = 420.0;
            p.lfo1_wave = LfoWave::SawDown;
            p.lfo1_filter_amt = 2.2;
            p.f_loop = true;
            p.f_attack_s = 0.15;
            p.f_decay_s = 0.35;
            p.a_sustain = 0.95;
        }
        "wind_noise_riser" => {
            p.osc1_level = 0.0;
            p.osc2_level = 0.0;
            p.sub_level = 0.0;
            p.noise_level = 0.95;
            p.noise_pink = true;
            p.cutoff_hz = 220.0;
            p.resonance = 0.78;
            p.filter_env_amt = 0.88;
            p.f_attack_s = 2.0;
            p.f_decay_s = 0.5;
            p.f_sustain = 0.9;
            p.a_attack_s = 0.6;
            p.a_release_s = 0.8;
        }
        _ => return None,
    }
    Some(p)
}
