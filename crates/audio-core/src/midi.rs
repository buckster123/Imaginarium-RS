//! Standard MIDI File (`.mid`) import and export powered by `midly` (Unlicense).

use std::collections::BTreeMap;

use anyhow::Context;
use midly::{
    Format, Header, MetaMessage, MidiMessage, Smf, Timing, Track as MidiTrack, TrackEvent,
    TrackEventKind,
};

use crate::types::{NoteEvent, Pattern};

const EXPORT_PPQ: u16 = 480;

/// Import a Standard MIDI File (`.mid`) into an Audio Forge `Pattern` plus optional detected BPM.
pub fn import_midi_bytes(bytes: &[u8], pattern_id: &str) -> anyhow::Result<(Pattern, Option<f64>)> {
    let smf = Smf::parse(bytes).context("parse Standard MIDI File")?;
    let ppq = match smf.header.timing {
        Timing::Metrical(t) => f64::from(t.as_int().max(1)),
        Timing::Timecode(fps, sub) => f64::from(fps.as_f32()) * f64::from(sub.max(1)),
    };

    let mut detected_bpm: Option<f64> = None;
    let mut events: Vec<NoteEvent> = Vec::new();
    let mut max_beat = 4.0f64;

    for track in &smf.tracks {
        let mut tick = 0u64;
        // Track active note-ons per (channel, key) -> (start_beat, velocity)
        let mut active: BTreeMap<(u8, u8), (f64, f32)> = BTreeMap::new();
        for ev in track {
            tick += u64::from(ev.delta.as_int());
            let beat = tick as f64 / ppq;
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::Tempo(us_per_beat)) => {
                    let us = u32::from(us_per_beat);
                    if us > 0 && detected_bpm.is_none() {
                        detected_bpm = Some((60_000_000.0 / f64::from(us)).clamp(30.0, 300.0));
                    }
                }
                TrackEventKind::Midi { channel, message } => {
                    let ch = channel.as_int();
                    match message {
                        MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                            let k = key.as_int();
                            let v = f32::from(vel.as_int()) / 127.0;
                            if let Some((start_b, prev_v)) = active.insert((ch, k), (beat, v)) {
                                let dur = (beat - start_b).max(0.0625);
                                max_beat = max_beat.max(start_b + dur);
                                events.push(NoteEvent {
                                    beat: round4(start_b),
                                    duration_beats: round4(dur),
                                    note: k,
                                    velocity: prev_v,
                                    probability: 1.0,
                                    ratchet: 1,
                                    expression: None,
                                });
                            }
                        }
                        MidiMessage::NoteOff { key, .. } | MidiMessage::NoteOn { key, .. } => {
                            let k = key.as_int();
                            if let Some((start_b, v)) = active.remove(&(ch, k)) {
                                let dur = (beat - start_b).max(0.0625);
                                max_beat = max_beat.max(start_b + dur);
                                events.push(NoteEvent {
                                    beat: round4(start_b),
                                    duration_beats: round4(dur),
                                    note: k,
                                    velocity: v,
                                    probability: 1.0,
                                    ratchet: 1,
                                    expression: None,
                                });
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        // Close any dangling note-ons cleanly
        for ((_, k), (start_b, v)) in active {
            let dur = 0.5;
            max_beat = max_beat.max(start_b + dur);
            events.push(NoteEvent {
                beat: round4(start_b),
                duration_beats: dur,
                note: k,
                velocity: v,
                probability: 1.0,
                ratchet: 1,
                expression: None,
            });
        }
    }

    events.sort_by(|a, b| a.beat.total_cmp(&b.beat).then_with(|| a.note.cmp(&b.note)));
    // Round length up to whole bars (4 beats)
    let length_beats = (max_beat / 4.0).ceil().max(1.0) * 4.0;
    Ok((
        Pattern {
            id: pattern_id.to_string(),
            length_beats,
            steps_per_beat: 4,
            events,
            automation: BTreeMap::new(),
        },
        detected_bpm,
    ))
}

/// Export an Audio Forge `Pattern` into a Format-0 Standard MIDI File (`.mid`).
pub fn export_pattern_to_midi_bytes(pattern: &Pattern, bpm: f64) -> anyhow::Result<Vec<u8>> {
    let clamped_bpm = bpm.clamp(30.0, 300.0);
    let us_per_beat = (60_000_000.0 / clamped_bpm).round() as u32;

    let mut raw_events: Vec<(u64, u8, MidiMessage)> = Vec::with_capacity(pattern.events.len() * 2);
    for ev in &pattern.events {
        let on_tick = (ev.beat.max(0.0) * f64::from(EXPORT_PPQ)).round() as u64;
        let off_tick = ((ev.beat.max(0.0) + ev.duration_beats.max(0.05)) * f64::from(EXPORT_PPQ))
            .round() as u64;
        let key = midly::num::u7::new(ev.note.min(127));
        let vel = midly::num::u7::new((ev.velocity.clamp(0.01, 1.0) * 127.0).round() as u8);
        raw_events.push((on_tick, 1, MidiMessage::NoteOn { key, vel }));
        raw_events.push((
            off_tick.max(on_tick + 1),
            0,
            MidiMessage::NoteOff {
                key,
                vel: midly::num::u7::new(0),
            },
        ));
    }
    raw_events.sort_by_key(|(tick, prio, _)| (*tick, *prio));

    let mut track: MidiTrack<'static> = MidiTrack::new();
    track.push(TrackEvent {
        delta: midly::num::u28::new(0),
        kind: TrackEventKind::Meta(MetaMessage::Tempo(midly::num::u24::new(
            us_per_beat.min(0x00FF_FFFF),
        ))),
    });

    let mut prev_tick = 0u64;
    for (tick, _, msg) in raw_events {
        let delta = tick.saturating_sub(prev_tick).min(0x0FFF_FFFF) as u32;
        prev_tick = tick;
        track.push(TrackEvent {
            delta: midly::num::u28::new(delta),
            kind: TrackEventKind::Midi {
                channel: midly::num::u4::new(0),
                message: msg,
            },
        });
    }
    track.push(TrackEvent {
        delta: midly::num::u28::new(0),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });

    let smf = Smf {
        header: Header {
            format: Format::SingleTrack,
            timing: Timing::Metrical(midly::num::u15::new(EXPORT_PPQ)),
        },
        tracks: vec![track],
    };
    let mut buf = Vec::new();
    smf.write(&mut buf)
        .map_err(|e| anyhow::anyhow!("serialize Standard MIDI File: {e}"))?;
    Ok(buf)
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
