//! Single unified `AudioCommand` mutation bus shared by MCP, CLI, HTTP, and Vue UI.
//! Enforces `LockMode` (`Unlocked`, `SoftGuard`, `HardLock`) and emits `DuplexEvent`s.

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::types::{
    Actor, AudioProject, AutomationLane, AutomationPoint, AuxSend, Bus, BusId, ClipPlacement,
    DuplexEvent, GrooveConfig, LockMode, NoteEvent, ParamPath, Pattern, PatternId, SampleAsset,
    SoundSource, TempoPoint, Track, TrackId,
};

/// Canonical mutation verb dispatched by every agent or human operator.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AudioCommand {
    /// Update project tempo map (or set a single global BPM).
    SetTempo {
        bpm: f64,
        #[serde(default)]
        at_beat: f64,
    },
    /// Create or replace a full pattern.
    UpsertPattern { pattern: Pattern },
    /// Patch a beat range inside an existing pattern (remove in `[a, b)` then add events).
    PatchPatternEvents {
        pattern_id: PatternId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remove_range: Option<(f64, f64)>,
        #[serde(default)]
        add: Vec<NoteEvent>,
    },
    /// Place a pattern clip onto a track timeline.
    PlaceClip {
        track_id: TrackId,
        pattern_id: PatternId,
        start_beat: f64,
        #[serde(default = "default_repeats")]
        repeats: u32,
    },
    /// Clear clips on a track (optionally only matching a specific `pattern_id`).
    ClearClips {
        track_id: TrackId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern_id: Option<PatternId>,
    },
    /// Set automation points on a pattern for a canonical parameter path.
    SetAutomation {
        pattern_id: PatternId,
        target: ParamPath,
        points: Vec<AutomationPoint>,
    },
    /// Create or replace a track with its instrument/sampler `SoundSource`.
    CreateTrack {
        track_id: TrackId,
        name: String,
        source: SoundSource,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bus_id: Option<BusId>,
    },
    /// Delete a track by ID.
    DeleteTrack { track_id: TrackId },
    /// Create or update a mixing bus.
    UpsertBus { bus: Bus },
    /// Register an audio sample asset in the project's `sample_vault`.
    RegisterSample { asset: SampleAsset },
    /// Set any canonical parameter path (`track.<id>.gain_db`, `track.<id>.pan`,
    /// `track.<id>.inst.<param>`, `master.gain_db`).
    SetParam { target: ParamPath, value: f64 },
    /// Update mixer controls on a track.
    SetMixer {
        track_id: TrackId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gain_db: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pan: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mute: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        solo: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bus_id: Option<Option<BusId>>,
    },
    /// Pin or release a `LockMode` on any canonical path (`track.<id>`, `track.<id>.inst.cutoff`, etc.).
    SetLock { path: String, mode: LockMode },
    /// Insert or replace an FX slot (e.g. `sidechain_comp`, `reverb`, `delay`, `chorus`) on a track.
    UpsertTrackFx {
        track_id: TrackId,
        slot: crate::types::FxSlot,
    },
    /// Remove an FX slot by ID from a track.
    RemoveTrackFx { track_id: TrackId, fx_id: String },
    /// Enable, update, or disable Phase 7 `Ratio-Gravity` spring-physics microtonal tuning.
    SetTuning {
        tuning: Option<crate::tuning::RatioGravityConfig>,
    },
    /// Configure parallel aux sends on a track feeding shared stereo Return buses.
    SetTrackSends {
        track_id: TrackId,
        sends: Vec<AuxSend>,
    },
    /// Insert or replace a song-timeline multi-bar automation lane (instrument, FX, mixer, or master).
    UpsertAutomationLane { lane: AutomationLane },
    /// Remove a song-timeline automation lane by ID.
    RemoveAutomationLane { lane_id: String },
    /// Set or clear groove/swing/humanization on a track (or project-wide when `track_id` is `None`).
    SetGroove {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track_id: Option<TrackId>,
        groove: Option<GrooveConfig>,
    },
    /// Insert or replace a master bus FX slot (e.g., `dynamic_eq3`, `aw_totape`, `tp_limiter`).
    UpsertMasterFx { slot: crate::types::FxSlot },
    /// Remove a master bus FX slot by ID.
    RemoveMasterFx { fx_id: String },
}

fn default_repeats() -> u32 {
    1
}

/// Outcome of applying one `AudioCommand` through the full-duplex gate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandOutcome {
    pub applied: bool,
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<DuplexEvent>,
}

/// Check `LockMode` for an actor targeting `path`, including any `HardLock` placed on a
/// descendant path beneath a container (`track.<id>.*`, `pattern.<id>.*`, `bus.<id>.*`).
fn check_lock(
    project: &AudioProject,
    actor: Actor,
    path: &str,
    check_descendants: bool,
    warnings: &mut Vec<String>,
    events: &mut Vec<DuplexEvent>,
) -> bool {
    if actor == Actor::Human {
        return true;
    }
    if check_descendants {
        let prefix = format!("{path}.");
        if let Some((locked_subpath, _)) = project
            .locks
            .iter()
            .find(|(k, &m)| m == LockMode::HardLock && k.starts_with(&prefix))
        {
            let msg = format!(
                "path '{path}' has HardLock descendant '{locked_subpath}'; agent container mutation rejected"
            );
            warnings.push(msg.clone());
            events.push(DuplexEvent::LockRejected {
                at: Utc::now(),
                actor,
                path: locked_subpath.clone(),
                detail: msg,
            });
            return false;
        }
    }
    match project.effective_lock(path) {
        LockMode::Unlocked => true,
        LockMode::SoftGuard => {
            let msg = format!(
                "path '{path}' is under SoftGuard lock (human-nudged); applied with warning"
            );
            warnings.push(msg.clone());
            events.push(DuplexEvent::SoftGuardCrossed {
                at: Utc::now(),
                actor,
                path: path.to_string(),
                detail: msg,
            });
            true
        }
        LockMode::HardLock => {
            let msg = format!("path '{path}' is under HardLock; agent mutation rejected");
            warnings.push(msg.clone());
            events.push(DuplexEvent::LockRejected {
                at: Utc::now(),
                actor,
                path: path.to_string(),
                detail: msg,
            });
            false
        }
    }
}

fn sanitize_automation_points(points: &mut [AutomationPoint]) -> anyhow::Result<()> {
    for pt in points.iter_mut() {
        if !pt.beat.is_finite() || !pt.value.is_finite() {
            anyhow::bail!("automation point beat and value must be finite");
        }
        pt.beat = pt.beat.max(0.0);
        pt.value = pt.value.clamp(-1_000_000.0, 1_000_000.0);
    }
    points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    Ok(())
}

/// Apply a single `AudioCommand` to `project`, enforcing `LockMode` and collecting
/// any `DuplexEvent`s generated by the mutation.
pub fn apply_command(
    project: &mut AudioProject,
    actor: Actor,
    cmd: AudioCommand,
) -> anyhow::Result<CommandOutcome> {
    let mut warnings = Vec::new();
    let mut events = Vec::new();
    let now = Utc::now();

    let target_path = match &cmd {
        AudioCommand::SetTempo { .. } => "project.bpm".to_string(),
        AudioCommand::UpsertPattern { pattern } => format!("pattern.{}", pattern.id),
        AudioCommand::PatchPatternEvents { pattern_id, .. } => format!("pattern.{pattern_id}"),
        AudioCommand::PlaceClip { track_id, .. } => format!("track.{track_id}.clips"),
        AudioCommand::ClearClips { track_id, .. } => format!("track.{track_id}.clips"),
        AudioCommand::SetAutomation {
            pattern_id, target, ..
        } => format!("pattern.{pattern_id}.auto.{target}"),
        AudioCommand::CreateTrack { track_id, .. } => format!("track.{track_id}"),
        AudioCommand::DeleteTrack { track_id } => format!("track.{track_id}"),
        AudioCommand::UpsertBus { bus } => format!("bus.{}", bus.id),
        AudioCommand::RegisterSample { asset } => format!("sample.{}", asset.id),
        AudioCommand::SetParam { target, .. } => target.clone(),
        AudioCommand::SetMixer { track_id, .. } => format!("track.{track_id}.mixer"),
        AudioCommand::SetLock { path, .. } => path.clone(),
        AudioCommand::UpsertTrackFx { track_id, slot } => {
            format!("track.{track_id}.fx.{}", slot.id)
        }
        AudioCommand::RemoveTrackFx { track_id, fx_id } => format!("track.{track_id}.fx.{fx_id}"),
        AudioCommand::SetTuning { .. } => "project.tuning".to_string(),
        AudioCommand::SetTrackSends { track_id, .. } => format!("track.{track_id}.sends"),
        AudioCommand::UpsertAutomationLane { lane } => format!("automation.{}", lane.id),
        AudioCommand::RemoveAutomationLane { lane_id } => format!("automation.{lane_id}"),
        AudioCommand::SetGroove { track_id, .. } => match track_id {
            Some(tid) => format!("track.{tid}.groove"),
            None => "project.groove".to_string(),
        },
        AudioCommand::UpsertMasterFx { slot } => format!("master.fx.{}", slot.id),
        AudioCommand::RemoveMasterFx { fx_id } => format!("master.fx.{fx_id}"),
    };

    // Agents cannot unlock or downgrade a HardLock via SetLock.
    if let AudioCommand::SetLock { path, mode } = &cmd {
        if actor == Actor::Agent && project.effective_lock(path) == LockMode::HardLock {
            let msg = format!("agent cannot change HardLock on '{path}'");
            warnings.push(msg.clone());
            events.push(DuplexEvent::LockRejected {
                at: now,
                actor,
                path: path.clone(),
                detail: msg,
            });
            return Ok(CommandOutcome {
                applied: false,
                path: target_path,
                warnings,
                events,
            });
        }
        if *mode == LockMode::Unlocked {
            project.locks.remove(path);
        } else {
            project.locks.insert(path.clone(), *mode);
        }
        project.updated_at = now;
        events.push(DuplexEvent::LockChanged {
            at: now,
            actor,
            path: path.clone(),
            mode: *mode,
        });
        return Ok(CommandOutcome {
            applied: true,
            path: target_path,
            warnings,
            events,
        });
    }

    let is_container_replace = matches!(
        &cmd,
        AudioCommand::CreateTrack { .. }
            | AudioCommand::DeleteTrack { .. }
            | AudioCommand::UpsertPattern { .. }
            | AudioCommand::UpsertBus { .. }
            | AudioCommand::ClearClips { .. }
    );
    if !check_lock(
        project,
        actor,
        &target_path,
        is_container_replace,
        &mut warnings,
        &mut events,
    ) {
        return Ok(CommandOutcome {
            applied: false,
            path: target_path,
            warnings,
            events,
        });
    }
    // Also enforce lock on the controlled parameter path for automation commands.
    let extra_auto_target: Option<String> = match &cmd {
        AudioCommand::SetAutomation { target, .. } => Some(target.clone()),
        AudioCommand::UpsertAutomationLane { lane } => Some(lane.target.clone()),
        AudioCommand::RemoveAutomationLane { lane_id } => project
            .automation_lanes
            .iter()
            .find(|l| l.id == *lane_id)
            .map(|l| l.target.clone()),
        _ => None,
    };
    if let Some(ref auto_tgt) = extra_auto_target {
        if !check_lock(project, actor, auto_tgt, false, &mut warnings, &mut events) {
            return Ok(CommandOutcome {
                applied: false,
                path: target_path,
                warnings,
                events,
            });
        }
    }

    let mut gesture_value: Option<f64> = None;
    let gesture_detail: String;

    match cmd {
        AudioCommand::SetTempo { bpm, at_beat } => {
            if !bpm.is_finite() || !at_beat.is_finite() {
                anyhow::bail!("tempo bpm and at_beat must be finite");
            }
            let clamped = bpm.clamp(30.0, 300.0);
            let beat = at_beat.max(0.0);
            project.bpm_map.retain(|p| (p.beat - beat).abs() > 1e-6);
            project.bpm_map.push(TempoPoint { beat, bpm: clamped });
            project.bpm_map.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            gesture_value = Some(clamped);
            gesture_detail = format!("set tempo {clamped:.2} BPM at beat {beat:.2}");
        }
        AudioCommand::UpsertPattern { mut pattern } => {
            if !pattern.length_beats.is_finite() || pattern.length_beats <= 0.0 {
                anyhow::bail!("pattern length_beats must be finite and > 0");
            }
            for points in pattern.automation.values_mut() {
                sanitize_automation_points(points)?;
            }
            pattern.events.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            let pid = pattern.id.clone();
            let ev_n = pattern.events.len();
            project.patterns.insert(pid.clone(), pattern);
            gesture_detail = format!("upserted pattern '{pid}' ({ev_n} events)");
        }
        AudioCommand::PatchPatternEvents {
            pattern_id,
            remove_range,
            add,
        } => {
            let pat = project
                .patterns
                .get_mut(&pattern_id)
                .ok_or_else(|| anyhow::anyhow!("pattern not found: {pattern_id}"))?;
            if let Some((lo, hi)) = remove_range {
                pat.events.retain(|e| e.beat < lo || e.beat >= hi);
            }
            let added = add.len();
            pat.events.extend(add);
            pat.events.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            gesture_detail = format!("patched pattern '{pattern_id}' (+{added} events)");
        }
        AudioCommand::PlaceClip {
            track_id,
            pattern_id,
            start_beat,
            repeats,
        } => {
            if !start_beat.is_finite() {
                anyhow::bail!("clip start_beat must be finite");
            }
            if !project.patterns.contains_key(&pattern_id) {
                anyhow::bail!("pattern not found: {pattern_id}");
            }
            let tr = project
                .tracks
                .get_mut(&track_id)
                .ok_or_else(|| anyhow::anyhow!("track not found: {track_id}"))?;
            tr.clips.push(ClipPlacement {
                pattern_id: pattern_id.clone(),
                start_beat: start_beat.max(0.0),
                repeats: repeats.max(1),
            });
            tr.clips
                .sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
            gesture_detail =
                format!("placed '{pattern_id}' on '{track_id}' @ beat {start_beat:.2} x{repeats}");
        }
        AudioCommand::ClearClips {
            track_id,
            pattern_id,
        } => {
            let tr = project
                .tracks
                .get_mut(&track_id)
                .ok_or_else(|| anyhow::anyhow!("track not found: {track_id}"))?;
            match pattern_id {
                Some(ref pid) => tr.clips.retain(|c| &c.pattern_id != pid),
                None => tr.clips.clear(),
            }
            gesture_detail = format!("cleared clips on '{track_id}'");
        }
        AudioCommand::SetAutomation {
            pattern_id,
            target,
            mut points,
        } => {
            sanitize_automation_points(&mut points)?;
            let pat = project
                .patterns
                .get_mut(&pattern_id)
                .ok_or_else(|| anyhow::anyhow!("pattern not found: {pattern_id}"))?;
            pat.automation.insert(target.clone(), points);
            gesture_detail = format!("updated automation '{target}' on pattern '{pattern_id}'");
        }
        AudioCommand::CreateTrack {
            track_id,
            name,
            source,
            bus_id,
        } => {
            // Preserve existing arrangement clips, FX rack, sends, groove, and mixer settings
            // when re-mounting a synth/plugin on an existing track.
            let (
                existing_clips,
                existing_sends,
                existing_groove,
                existing_fx,
                gain_db,
                pan,
                mute,
                solo,
                prev_bus,
            ) = project
                .tracks
                .get(&track_id)
                .map(|t| {
                    (
                        t.clips.clone(),
                        t.sends.clone(),
                        t.groove.clone(),
                        t.fx.clone(),
                        t.gain_db,
                        t.pan,
                        t.mute,
                        t.solo,
                        t.bus_id.clone(),
                    )
                })
                .unwrap_or((
                    Vec::new(),
                    Vec::new(),
                    None,
                    Vec::new(),
                    0.0,
                    0.0,
                    false,
                    false,
                    None,
                ));
            project.tracks.insert(
                track_id.clone(),
                Track {
                    id: track_id.clone(),
                    name: name.clone(),
                    source,
                    clips: existing_clips,
                    gain_db,
                    pan,
                    mute,
                    solo,
                    bus_id: bus_id.or(prev_bus),
                    sends: existing_sends,
                    groove: existing_groove,
                    fx: existing_fx,
                },
            );
            gesture_detail = format!("created/updated track '{track_id}' ({name})");
        }
        AudioCommand::DeleteTrack { track_id } => {
            project.tracks.remove(&track_id);
            gesture_detail = format!("deleted track '{track_id}'");
        }
        AudioCommand::UpsertBus { bus } => {
            let bid = bus.id.clone();
            project.buses.insert(bid.clone(), bus);
            gesture_detail = format!("upserted bus '{bid}'");
        }
        AudioCommand::RegisterSample { asset } => {
            let sid = asset.id.clone();
            project.sample_vault.insert(sid.clone(), asset);
            gesture_detail = format!("registered sample '{sid}'");
        }
        AudioCommand::SetParam { target, value } => {
            apply_canonical_param(project, &target, value)?;
            gesture_value = Some(value);
            gesture_detail = format!("set {target} = {value:.4}");
        }
        AudioCommand::SetMixer {
            track_id,
            gain_db,
            pan,
            mute,
            solo,
            bus_id,
        } => {
            let tr = project
                .tracks
                .get_mut(&track_id)
                .ok_or_else(|| anyhow::anyhow!("track not found: {track_id}"))?;
            if let Some(g) = gain_db {
                if !g.is_finite() {
                    anyhow::bail!("mixer gain_db must be finite");
                }
                tr.gain_db = g.clamp(-96.0, 18.0);
                gesture_value = Some(f64::from(tr.gain_db));
            }
            if let Some(p) = pan {
                if !p.is_finite() {
                    anyhow::bail!("mixer pan must be finite");
                }
                tr.pan = p.clamp(-1.0, 1.0);
            }
            if let Some(m) = mute {
                tr.mute = m;
            }
            if let Some(s) = solo {
                tr.solo = s;
            }
            if let Some(b) = bus_id {
                tr.bus_id = b;
            }
            gesture_detail = format!("updated mixer on '{track_id}'");
        }
        AudioCommand::SetLock { .. } => unreachable!(),
        AudioCommand::UpsertTrackFx { track_id, slot } => {
            let tr = project
                .tracks
                .get_mut(&track_id)
                .ok_or_else(|| anyhow::anyhow!("track not found: {track_id}"))?;
            let fid = slot.id.clone();
            if let Some(existing) = tr.fx.iter_mut().find(|f| f.id == fid) {
                *existing = slot;
            } else {
                tr.fx.push(slot);
            }
            gesture_detail = format!("upserted fx '{fid}' on track '{track_id}'");
        }
        AudioCommand::RemoveTrackFx { track_id, fx_id } => {
            let tr = project
                .tracks
                .get_mut(&track_id)
                .ok_or_else(|| anyhow::anyhow!("track not found: {track_id}"))?;
            tr.fx.retain(|f| f.id != fx_id);
            gesture_detail = format!("removed fx '{fx_id}' from track '{track_id}'");
        }
        AudioCommand::SetTuning { tuning } => {
            let desc = match &tuning {
                Some(t) if t.enabled => format!(
                    "ratio-gravity ON (strength={:.2}, {}-limit, beat_subdiv={:?})",
                    t.just_strength, t.prime_limit, t.beat_lock_subdiv
                ),
                _ => "ratio-gravity OFF (12-TET)".into(),
            };
            project.tuning = tuning;
            gesture_detail = desc;
        }
        AudioCommand::SetTrackSends { track_id, sends } => {
            let tr = project
                .tracks
                .get_mut(&track_id)
                .ok_or_else(|| anyhow::anyhow!("track not found: {track_id}"))?;
            let count = sends.len();
            tr.sends = sends;
            gesture_detail = format!("updated {count} aux sends on track '{track_id}'");
        }
        AudioCommand::UpsertAutomationLane { mut lane } => {
            sanitize_automation_points(&mut lane.points)?;
            let lid = lane.id.clone();
            let tgt = lane.target.clone();
            if let Some(existing) = project.automation_lanes.iter_mut().find(|l| l.id == lid) {
                *existing = lane;
            } else {
                project.automation_lanes.push(lane);
            }
            gesture_detail = format!("upserted automation lane '{lid}' -> '{tgt}'");
        }
        AudioCommand::RemoveAutomationLane { lane_id } => {
            project.automation_lanes.retain(|l| l.id != lane_id);
            gesture_detail = format!("removed automation lane '{lane_id}'");
        }
        AudioCommand::SetGroove { track_id, groove } => match track_id {
            Some(tid) => {
                let tr = project
                    .tracks
                    .get_mut(&tid)
                    .ok_or_else(|| anyhow::anyhow!("track not found: {tid}"))?;
                tr.groove = groove;
                gesture_detail = format!("updated groove on track '{tid}'");
            }
            None => {
                project.groove = groove;
                gesture_detail = "updated project default groove".to_string();
            }
        },
        AudioCommand::UpsertMasterFx { slot } => {
            let fid = slot.id.clone();
            if let Some(existing) = project.master_fx.iter_mut().find(|f| f.id == fid) {
                *existing = slot;
            } else {
                project.master_fx.push(slot);
            }
            gesture_detail = format!("upserted master fx '{fid}'");
        }
        AudioCommand::RemoveMasterFx { fx_id } => {
            project.master_fx.retain(|f| f.id != fx_id);
            gesture_detail = format!("removed master fx '{fx_id}'");
        }
    }

    project.updated_at = now;
    if actor == Actor::Human {
        events.push(DuplexEvent::HumanGesture {
            at: now,
            path: target_path.clone(),
            value: gesture_value,
            detail: gesture_detail,
        });
    }

    Ok(CommandOutcome {
        applied: true,
        path: target_path,
        warnings,
        events,
    })
}

fn apply_canonical_param(
    project: &mut AudioProject,
    target: &str,
    value: f64,
) -> anyhow::Result<()> {
    if !value.is_finite() {
        anyhow::bail!("param value must be finite");
    }
    if target == "master.gain_db" {
        project.master_gain_db = (value as f32).clamp(-96.0, 12.0);
        return Ok(());
    }
    let parts: Vec<&str> = target.split('.').collect();
    if parts.len() >= 4 && parts[0] == "master" && parts[1] == "fx" {
        let fx_id = parts[2];
        let param_key = parts[3..].join(".");
        if let Some(slot) = project.master_fx.iter_mut().find(|f| f.id == fx_id) {
            if param_key == "bypassed" {
                slot.bypassed = value >= 0.5;
            } else {
                slot.params.insert(param_key, value);
            }
            return Ok(());
        }
        anyhow::bail!("master fx slot '{fx_id}' not found");
    }
    if parts.len() >= 3 && parts[0] == "track" {
        let tid = parts[1];
        let tr = project
            .tracks
            .get_mut(tid)
            .ok_or_else(|| anyhow::anyhow!("track not found for param '{target}'"))?;
        match parts[2] {
            "gain_db" => {
                tr.gain_db = (value as f32).clamp(-96.0, 18.0);
                return Ok(());
            }
            "pan" => {
                tr.pan = (value as f32).clamp(-1.0, 1.0);
                return Ok(());
            }
            "inst" if parts.len() >= 4 => {
                let key = parts[3..].join(".");
                match &mut tr.source {
                    SoundSource::BasicSynth {
                        cutoff,
                        adsr,
                        params,
                        ..
                    } => {
                        match key.as_str() {
                            "cutoff" => *cutoff = (value as f32).clamp(0.0, 1.0),
                            "attack_s" => adsr.attack_s = (value as f32).clamp(0.0005, 5.0),
                            "decay_s" => adsr.decay_s = (value as f32).clamp(0.001, 5.0),
                            "sustain" => adsr.sustain = (value as f32).clamp(0.0, 1.0),
                            "release_s" => adsr.release_s = (value as f32).clamp(0.001, 10.0),
                            _ => {
                                params.insert(key, value);
                            }
                        }
                        return Ok(());
                    }
                    SoundSource::NativeSynth { params, .. }
                    | SoundSource::LiveDsp { params, .. }
                    | SoundSource::SoundFont { params, .. }
                    | SoundSource::SfzInstrument { params, .. }
                    | SoundSource::ClapPlugin { params, .. } => {
                        params.insert(key, value);
                        return Ok(());
                    }
                    SoundSource::Sampler { adsr, .. } => {
                        match key.as_str() {
                            "attack_s" => adsr.attack_s = (value as f32).clamp(0.0005, 5.0),
                            "decay_s" => adsr.decay_s = (value as f32).clamp(0.001, 5.0),
                            "sustain" => adsr.sustain = (value as f32).clamp(0.0, 1.0),
                            "release_s" => adsr.release_s = (value as f32).clamp(0.001, 10.0),
                            other => anyhow::bail!("unknown sampler param '{other}'"),
                        }
                        return Ok(());
                    }
                    SoundSource::SlicedKit { .. } => {
                        anyhow::bail!("use SetParam on track.{tid}.gain_db/pan or edit slices");
                    }
                }
            }
            "fx" if parts.len() >= 5 => {
                let fx_id = parts[3];
                let param_key = parts[4..].join(".");
                if let Some(slot) = tr.fx.iter_mut().find(|f| f.id == fx_id) {
                    if param_key == "bypassed" {
                        slot.bypassed = value >= 0.5;
                    } else {
                        slot.params.insert(param_key, value);
                    }
                    return Ok(());
                }
                anyhow::bail!("fx slot '{fx_id}' not found on track '{tid}'");
            }
            "send" if parts.len() >= 5 && parts[4] == "gain_db" => {
                let bid = parts[3];
                if let Some(send) = tr.sends.iter_mut().find(|s| s.bus_id == bid) {
                    send.gain_db = (value as f32).clamp(-96.0, 12.0);
                    return Ok(());
                }
                anyhow::bail!("aux send to bus '{bid}' not found on track '{tid}'");
            }
            _ => {}
        }
    }
    anyhow::bail!("unrecognized canonical parameter path: '{target}'")
}
