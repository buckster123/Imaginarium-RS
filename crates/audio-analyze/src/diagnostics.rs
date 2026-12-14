//! Automated mix-engineering diagnostic rules for text-only & omni-modal agents.
//!
//! Spots clipping/hot True Peak, loudness extremes, simultaneous stem-vs-stem
//! frequency masking clashes, low-end stereo spread, phase cancellation, DC
//! offset, and severe spectral imbalance.

use std::collections::BTreeMap;

use crate::loudness::round2;
use crate::spectral::SpectralAnalysis;
use crate::types::{DiagnosticSeverity, MasterAnalysis, MixDiagnostic, SevenBandsDb, StemAnalysis};

/// Run all master + stem-vs-stem mix engineering diagnostics.
pub fn run_diagnostics(
    master: &MasterAnalysis,
    stems: &[StemAnalysis],
    stem_spectra: &BTreeMap<String, SpectralAnalysis>,
    bpm: f64,
) -> Vec<MixDiagnostic> {
    let mut out = Vec::new();

    // 1. True Peak / Hard Clipping check
    if master.clipping_samples > 0 || master.true_peak_dbtp > -0.15 {
        let severity = if master.clipping_samples > 0 || master.true_peak_dbtp > 0.0 {
            DiagnosticSeverity::Error
        } else {
            DiagnosticSeverity::Warn
        };
        let hottest = stems
            .iter()
            .max_by(|a, b| a.true_peak_dbtp.total_cmp(&b.true_peak_dbtp))
            .map(|s| s.track_id.clone());
        let tracks = hottest.clone().into_iter().collect::<Vec<_>>();
        let suggested = match hottest {
            Some(ref tid) => format!(
                "Lower master_gain_db by {:.1} dB or trim track '{tid}' gain_db to restore <= -1.0 dBTP headroom.",
                (master.true_peak_dbtp + 1.0).max(1.0)
            ),
            None => format!(
                "Lower master_gain_db by {:.1} dB to restore <= -1.0 dBTP headroom.",
                (master.true_peak_dbtp + 1.0).max(1.0)
            ),
        };
        out.push(MixDiagnostic {
            severity,
            code: "clipping_or_true_peak_hot".into(),
            tracks,
            band: None,
            detail: format!(
                "Master True Peak is {:.2} dBTP ({} clipped samples); inter-sample overs risk distortion on streaming/ref-audio pipelines.",
                master.true_peak_dbtp, master.clipping_samples
            ),
            suggested_action: Some(suggested),
        });
    }

    // 2. Loudness target sanity
    if master.rms_dbfs > -65.0 {
        if master.integrated_lufs > -6.5 {
            out.push(MixDiagnostic {
                severity: DiagnosticSeverity::Warn,
                code: "loudness_too_hot".into(),
                tracks: Vec::new(),
                band: None,
                detail: format!(
                    "Integrated loudness is {:.1} LUFS (crest {:.1} dB); mix is heavily squashed.",
                    master.integrated_lufs, master.crest_factor_db
                ),
                suggested_action: Some(
                    "Pull master_gain_db or track faders down 3–4 dB to preserve transient punch (-14 to -9 LUFS target).".into(),
                ),
            });
        } else if master.integrated_lufs < -26.0 {
            out.push(MixDiagnostic {
                severity: DiagnosticSeverity::Info,
                code: "loudness_too_quiet".into(),
                tracks: Vec::new(),
                band: None,
                detail: format!(
                    "Integrated loudness is {:.1} LUFS (quiet for club/streaming or ref-audio conditioning).",
                    master.integrated_lufs
                ),
                suggested_action: Some(
                    "Raise track faders or master_gain_db toward -14..-10 LUFS.".into(),
                ),
            });
        }
    }

    // 3. DC offset check
    if master.dc_offset > 0.01 {
        out.push(MixDiagnostic {
            severity: DiagnosticSeverity::Warn,
            code: "dc_offset".into(),
            tracks: Vec::new(),
            band: None,
            detail: format!(
                "Detected asymmetric DC offset ({:.4}) on master output.",
                master.dc_offset
            ),
            suggested_action: Some(
                "Insert a 20 Hz high-pass / DC blocker on offending track.".into(),
            ),
        });
    }

    // 4. Phase cancellation & Low-end stereo spread
    if master.rms_dbfs > -65.0 && master.stereo_correlation < 0.0 {
        out.push(MixDiagnostic {
            severity: DiagnosticSeverity::Warn,
            code: "phase_cancellation".into(),
            tracks: Vec::new(),
            band: None,
            detail: format!(
                "Master stereo phase correlation is {:.2} (< 0.0); mono playback will suffer phase cancellation.",
                master.stereo_correlation
            ),
            suggested_action: Some(
                "Center opposing panned/inverted elements or narrow stereo width.".into(),
            ),
        });
    }

    // Check per-stem low-end stereo spread (< 120 Hz)
    for s in stems {
        let low_energy = s.bands_db.sub_20_60.max(s.bands_db.bass_60_250);
        if low_energy > -28.0 && s.low_end_correlation < 0.72 {
            out.push(MixDiagnostic {
                severity: DiagnosticSeverity::Info,
                code: "low_end_stereo_spread".into(),
                tracks: vec![s.track_id.clone()],
                band: Some("sub_20_60".into()),
                detail: format!(
                    "Track '{}' carries strong low end ({:.1} dB) with <120 Hz correlation {:.2}; mono-sum recommended.",
                    s.track_id, low_energy, s.low_end_correlation
                ),
                suggested_action: Some(format!(
                    "Center track '{}' pan toward 0.0 or mono-sum below 120 Hz.",
                    s.track_id
                )),
            });
        }
    }
    if stems.is_empty() {
        let low_energy = master.bands_db.sub_20_60.max(master.bands_db.bass_60_250);
        if low_energy > -28.0 && master.low_end_correlation < 0.72 {
            out.push(MixDiagnostic {
                severity: DiagnosticSeverity::Info,
                code: "low_end_stereo_spread".into(),
                tracks: Vec::new(),
                band: Some("sub_20_60".into()),
                detail: format!(
                    "Master low end (<120 Hz) has stereo correlation {:.2}; mono-sum recommended for club translation.",
                    master.low_end_correlation
                ),
                suggested_action: Some("Center sub/bass tracks or high-pass stereo side channel below 120 Hz.".into()),
            });
        }
    }

    // 5. Stem-vs-Stem Simultaneous Frequency Masking Clash Detector
    // Focus primarily on critical masking bands: sub (0), bass (1), low_mid (2), mid (3).
    let ids: Vec<&String> = stem_spectra.keys().collect();
    for i in 0..ids.len() {
        for j in (i + 1)..ids.len() {
            let id_a = ids[i];
            let id_b = ids[j];
            let spec_a = &stem_spectra[id_a];
            let spec_b = &stem_spectra[id_b];
            let n_frames = spec_a.frame_bands_db.len().min(spec_b.frame_bands_db.len());
            if n_frames == 0 {
                continue;
            }
            let frame_sec = spec_a.hop_size as f64 / f64::from(spec_a.sample_rate.max(1));
            let beat_sec = 60.0 / bpm.clamp(30.0, 300.0);

            for band_idx in 0..4 {
                // Thresholds tuned so real low-end / low-mid simultaneous clashes fire cleanly
                // without false-alarming quiet tails.
                let energy_thresh_db: f32 = if band_idx <= 1 { -26.0 } else { -24.0 };
                let mut overlap_frames = 0usize;
                let mut active_union_frames = 0usize;
                let mut peak_sum_excess = 0.0f32;
                let mut clash_beats: Vec<u32> = Vec::new();

                for f in 0..n_frames {
                    let da = spec_a.frame_bands_db[f][band_idx];
                    let db = spec_b.frame_bands_db[f][band_idx];
                    let a_hot = da > energy_thresh_db;
                    let b_hot = db > energy_thresh_db;
                    if a_hot || b_hot {
                        active_union_frames += 1;
                    }
                    if a_hot && b_hot && (da - db).abs() <= 10.0 {
                        overlap_frames += 1;
                        let overlap_margin = da.min(db) - energy_thresh_db;
                        if overlap_margin > peak_sum_excess {
                            peak_sum_excess = overlap_margin;
                        }
                        let beat_num = ((f as f64 * frame_sec / beat_sec).floor() as u32) + 1;
                        if clash_beats.last().copied() != Some(beat_num) && clash_beats.len() < 8 {
                            clash_beats.push(beat_num);
                        }
                    }
                }

                // Trigger if simultaneous overlap spans >= 6 frames (~64ms) and >= 12% of union activity
                let overlap_ratio = overlap_frames as f32 / active_union_frames.max(1) as f32;
                if overlap_frames >= 6 && overlap_ratio >= 0.12 {
                    let band_name = SevenBandsDb::NAMES[band_idx];
                    let severity = if overlap_ratio >= 0.28 || peak_sum_excess >= 8.0 {
                        DiagnosticSeverity::Warn
                    } else {
                        DiagnosticSeverity::Info
                    };
                    let beats_str = if clash_beats.is_empty() {
                        String::new()
                    } else {
                        let list = clash_beats
                            .iter()
                            .take(6)
                            .map(|b| b.to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!(" on beats [{list}]")
                    };
                    out.push(MixDiagnostic {
                        severity,
                        code: "frequency_masking".into(),
                        tracks: vec![id_a.clone(), id_b.clone()],
                        band: Some(band_name.into()),
                        detail: format!(
                            "Simultaneous {band_name} overlap between '{id_a}' and '{id_b}' (+{:.1} dB above floor, {:.0}% co-active{beats_str}).",
                            round2(peak_sum_excess),
                            overlap_ratio * 100.0
                        ),
                        suggested_action: Some(format!(
                            "Carve '{id_b}' in {band_name} (shift octave, tighten cutoff, trim gain_db, or syncopate off beats where '{id_a}' hits)."
                        )),
                    });
                }
            }
        }
    }

    // 6. Mk1.2 Studio Smile Mix Coach: spectral mud, boxy 500–2k Hz buildup & dark air vacuum!
    if master.rms_dbfs > -55.0 {
        let mud_diff = master.bands_db.low_mid_250_500 - master.bands_db.mid_500_2k;
        if mud_diff > 9.0 && master.bands_db.low_mid_250_500 > -22.0 {
            out.push(MixDiagnostic {
                severity: DiagnosticSeverity::Info,
                code: "spectral_mud".into(),
                tracks: Vec::new(),
                band: Some("low_mid_250_500".into()),
                detail: format!(
                    "Low-mid (250–500 Hz) sits +{:.1} dB above mid (500–2k Hz); mix may sound boxy or muddy.",
                    round2(mud_diff)
                ),
                suggested_action: Some(
                    "Open filter cutoff or attenuate 250–500 Hz buildup on bass/pad layers.".into(),
                ),
            });
        }

        let boxy_diff = master.bands_db.mid_500_2k - master.bands_db.bass_60_250;
        if boxy_diff > 2.5 && master.bands_db.mid_500_2k > -21.0 {
            out.push(MixDiagnostic {
                severity: DiagnosticSeverity::Info,
                code: "boxy_mid_buildup".into(),
                tracks: Vec::new(),
                band: Some("mid_500_2k".into()),
                detail: format!(
                    "Mid-range (500–2k Hz at {:.1} dB) sits +{:.1} dB above bass ({:.1} dB); can sound congested or 'toy synth'.",
                    master.bands_db.mid_500_2k,
                    round2(boxy_diff),
                    master.bands_db.bass_60_250
                ),
                suggested_action: Some(format!(
                    "Add eq3/master_bus with mid_db={:.1} (mid_hz=1050) or trim mid-heavy synth leads.",
                    -(boxy_diff + 1.5).clamp(2.0, 6.0)
                )),
            });
        }

        if master.bands_db.presence_6k_12k < -42.5 && master.bands_db.air_12k_20k < -50.0 {
            out.push(MixDiagnostic {
                severity: DiagnosticSeverity::Info,
                code: "dark_air_vacuum".into(),
                tracks: Vec::new(),
                band: Some("presence_6k_12k".into()),
                detail: format!(
                    "Presence ({:.1} dB) and Air ({:.1} dB) are very dark (flatness {:.3}); mix may feel muffled or sterile.",
                    master.bands_db.presence_6k_12k,
                    master.bands_db.air_12k_20k,
                    master.spectral_flatness
                ),
                suggested_action: Some(
                    "Add air_exciter (amount=0.35, room_air_db=-44) or eq3 high_db=+3.5 (high_hz=6500) for silky studio sheen."
                        .into(),
                ),
            });
        }
    }

    out
}
