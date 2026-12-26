//! Unified full-duplex `VisualCommand` bus enforcing `LockMode` and emitting `VisualDuplexEvent`s.

use audio_core::{Actor, LockMode};
use serde::{Deserialize, Serialize};

use crate::model::{
    BlendMode, CameraRig, DmxFixture, LayerSource, MacroCue, SignalBinding, VisualDuplexEvent,
    VisualLayer, VisualProject, VisualValue,
};
use crate::safety::PhotosensitivityPolicy;
use crate::wgsl_params::extract_wgsl_manifest;

/// Atomic mutation dispatched by either a human (Vue VJ deck) or an AI agent (MCP/CLI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum VisualCommand {
    UpsertLayer {
        layer: VisualLayer,
    },
    RemoveLayer {
        layer_id: String,
    },
    SetLayerBlend {
        layer_id: String,
        #[serde(default)]
        opacity: Option<f32>,
        #[serde(default)]
        blend_mode: Option<BlendMode>,
        #[serde(default)]
        enabled: Option<bool>,
    },
    SetParam {
        path: String,
        value: VisualValue,
    },
    EvalWgslShader {
        layer_id: String,
        code: String,
        #[serde(default = "default_fs")]
        entry_point: String,
        #[serde(default)]
        feedback_taps: u8,
    },
    LoadIsfShader {
        layer_id: String,
        isf_path: String,
    },
    UpsertBinding {
        binding: SignalBinding,
    },
    RemoveBinding {
        binding_id: String,
    },
    SetCamera {
        layer_id: String,
        camera: CameraRig,
    },
    UpsertMacroCue {
        cue: MacroCue,
    },
    TriggerMacroCue {
        cue_name: String,
    },
    LinkAudio {
        #[serde(default)]
        audio_project_id: Option<String>,
        #[serde(default)]
        audio_source: Option<String>,
    },
    SetSafetyPolicy {
        policy: PhotosensitivityPolicy,
    },
    SetDmxFixture {
        fixture: DmxFixture,
    },
    ToggleLock {
        path: String,
        mode: LockMode,
    },
}

fn default_fs() -> String {
    "fs_main".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualCommandOutcome {
    pub applied: bool,
    pub summary: String,
    pub events: Vec<VisualDuplexEvent>,
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn check_lock(
    project: &VisualProject,
    actor: Actor,
    path: &str,
    check_descendants: bool,
    events: &mut Vec<VisualDuplexEvent>,
) -> bool {
    if actor == Actor::Human {
        return true;
    }
    if check_descendants {
        let prefix = format!("{path}.");
        if let Some((sub, _)) = project
            .locks
            .iter()
            .find(|(k, &m)| m == LockMode::HardLock && k.starts_with(&prefix))
        {
            events.push(VisualDuplexEvent::LockRejected {
                at: now_iso(),
                path: sub.clone(),
                detail: format!(
                    "agent container mutation on '{path}' blocked by HardLock descendant '{sub}'"
                ),
            });
            return false;
        }
    }
    match project.effective_lock(path) {
        LockMode::Unlocked => true,
        LockMode::SoftGuard => {
            events.push(VisualDuplexEvent::SoftGuardCrossed {
                at: now_iso(),
                path: path.to_string(),
                detail: format!("agent modified soft-guarded visual path '{path}'"),
            });
            true
        }
        LockMode::HardLock => {
            events.push(VisualDuplexEvent::LockRejected {
                at: now_iso(),
                path: path.to_string(),
                detail: format!("agent blocked by HardLock on '{path}'"),
            });
            false
        }
    }
}

fn camera_is_finite(cam: &CameraRig) -> bool {
    cam.position.iter().all(|v| v.is_finite())
        && cam.target.iter().all(|v| v.is_finite())
        && cam.fov_deg.is_finite()
        && cam.roll_deg.is_finite()
}

fn layer_is_finite(layer: &VisualLayer) -> bool {
    if !layer.opacity.is_finite() || !camera_is_finite(&layer.camera) {
        return false;
    }
    if !layer
        .manifest
        .params
        .iter()
        .all(|p| p.min.is_finite() && p.max.is_finite() && p.default.is_finite())
    {
        return false;
    }
    match &layer.source {
        LayerSource::LiveWgsl { uniforms, .. } | LayerSource::BuiltinPreset { uniforms, .. } => {
            uniforms.values().all(VisualValue::is_finite_value)
        }
        LayerSource::IsfShader { inputs, .. } => inputs.values().all(VisualValue::is_finite_value),
        LayerSource::SynthAnatomy { camera, .. } => camera_is_finite(camera),
        LayerSource::VectorOverlay { elements } => elements.iter().all(|el| match el {
            crate::model::VectorNode::Oscilloscope {
                y_norm,
                height_norm,
                stroke_px,
                ..
            } => y_norm.is_finite() && height_norm.is_finite() && stroke_px.is_finite(),
            crate::model::VectorNode::SpectrumBars {
                y_norm,
                height_norm,
                ..
            } => y_norm.is_finite() && height_norm.is_finite(),
            crate::model::VectorNode::TextBanner {
                x_norm,
                y_norm,
                size_px,
                ..
            } => x_norm.is_finite() && y_norm.is_finite() && size_px.is_finite(),
            crate::model::VectorNode::RingPulse {
                cx_norm,
                cy_norm,
                radius_norm,
                ..
            } => cx_norm.is_finite() && cy_norm.is_finite() && radius_norm.is_finite(),
        }),
        LayerSource::MediaFeed { .. } => true,
    }
}

/// Apply a single `VisualCommand` to `project`, enforcing `LockMode` and collecting `VisualDuplexEvent`s.
pub fn apply_visual_command(
    project: &mut VisualProject,
    actor: Actor,
    cmd: &VisualCommand,
) -> VisualCommandOutcome {
    let mut events = Vec::new();
    let applied = match cmd {
        VisualCommand::ToggleLock { path, mode } => {
            if actor == Actor::Agent && project.effective_lock(path) == LockMode::HardLock {
                events.push(VisualDuplexEvent::LockRejected {
                    at: now_iso(),
                    path: path.clone(),
                    detail: format!("agent cannot unlock HardLock on '{path}'"),
                });
                return VisualCommandOutcome {
                    applied: false,
                    summary: format!("rejected unlock on {path}"),
                    events,
                };
            }
            if *mode == LockMode::Unlocked {
                project.locks.remove(path);
            } else {
                project.locks.insert(path.clone(), *mode);
            }
            events.push(VisualDuplexEvent::LockChanged {
                at: now_iso(),
                path: path.clone(),
                mode: *mode,
            });
            project.updated_at = now_iso();
            return VisualCommandOutcome {
                applied: true,
                summary: format!("lock {path} -> {mode:?}"),
                events,
            };
        }

        VisualCommand::UpsertLayer { layer } => {
            let path = format!("scene.layer.{}", layer.id);
            if !layer_is_finite(layer) || !check_lock(project, actor, &path, true, &mut events) {
                false
            } else {
                let mut l = layer.clone();
                l.opacity = l.opacity.clamp(0.0, 1.0);
                if let LayerSource::LiveWgsl { code, .. } = &l.source {
                    if l.manifest.params.is_empty() {
                        l.manifest = extract_wgsl_manifest(code);
                    }
                }
                if let Some(existing) = project.layers.iter_mut().find(|x| x.id == l.id) {
                    *existing = l;
                } else {
                    project.layers.push(l);
                }
                true
            }
        }

        VisualCommand::RemoveLayer { layer_id } => {
            let path = format!("scene.layer.{layer_id}");
            if !check_lock(project, actor, &path, true, &mut events) {
                false
            } else {
                let before = project.layers.len();
                project.layers.retain(|l| l.id != *layer_id);
                project.layers.len() != before
            }
        }

        VisualCommand::SetLayerBlend {
            layer_id,
            opacity,
            blend_mode,
            enabled,
        } => {
            if opacity.is_some_and(|op| !op.is_finite()) {
                return VisualCommandOutcome {
                    applied: false,
                    summary: "rejected non-finite layer opacity".into(),
                    events,
                };
            }
            let path = format!("scene.layer.{layer_id}.opacity");
            if !check_lock(project, actor, &path, false, &mut events) {
                false
            } else if let Some(l) = project.layers.iter_mut().find(|x| x.id == *layer_id) {
                if let Some(op) = opacity {
                    l.opacity = op.clamp(0.0, 1.0);
                    if actor == Actor::Human {
                        events.push(VisualDuplexEvent::HumanGesture {
                            at: now_iso(),
                            path: path.clone(),
                            value: VisualValue::Float(l.opacity),
                            detail: format!("set {path} = {:.3}", l.opacity),
                        });
                    }
                }
                if let Some(bm) = blend_mode {
                    l.blend_mode = *bm;
                }
                if let Some(en) = enabled {
                    l.enabled = *en;
                }
                true
            } else {
                false
            }
        }

        VisualCommand::SetParam { path, value } => {
            if !value.is_finite_value() || !check_lock(project, actor, path, false, &mut events) {
                false
            } else {
                let ok = apply_param_path(project, path, value);
                if ok && actor == Actor::Human {
                    events.push(VisualDuplexEvent::HumanGesture {
                        at: now_iso(),
                        path: path.clone(),
                        value: value.clone(),
                        detail: format!("set {path}"),
                    });
                }
                ok
            }
        }

        VisualCommand::EvalWgslShader {
            layer_id,
            code,
            entry_point,
            feedback_taps,
        } => {
            let path = format!("scene.layer.{layer_id}.shader");
            if !check_lock(project, actor, &path, false, &mut events) {
                false
            } else {
                let manifest = extract_wgsl_manifest(code);
                let mut defaults = std::collections::BTreeMap::new();
                for p in &manifest.params {
                    defaults.insert(p.name.clone(), VisualValue::Float(p.default));
                }
                if let Some(l) = project.layers.iter_mut().find(|x| x.id == *layer_id) {
                    // Preserve existing user-tweaked uniform values where names overlap
                    if let LayerSource::LiveWgsl { uniforms, .. } = &l.source {
                        for (k, v) in uniforms {
                            if defaults.contains_key(k) {
                                defaults.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    l.source = LayerSource::LiveWgsl {
                        code: code.clone(),
                        entry_point: entry_point.clone(),
                        feedback_taps: (*feedback_taps).min(2),
                        uniforms: defaults,
                    };
                    l.manifest = manifest;
                } else {
                    project.layers.push(VisualLayer {
                        id: layer_id.clone(),
                        name: layer_id.clone(),
                        enabled: true,
                        opacity: 1.0,
                        blend_mode: BlendMode::Normal,
                        camera: CameraRig::default(),
                        source: LayerSource::LiveWgsl {
                            code: code.clone(),
                            entry_point: entry_point.clone(),
                            feedback_taps: (*feedback_taps).min(2),
                            uniforms: defaults,
                        },
                        manifest,
                    });
                }
                true
            }
        }

        VisualCommand::LoadIsfShader { layer_id, isf_path } => {
            let path = format!("scene.layer.{layer_id}.shader");
            if !check_lock(project, actor, &path, false, &mut events) {
                false
            } else if let Some(l) = project.layers.iter_mut().find(|x| x.id == *layer_id) {
                l.source = LayerSource::IsfShader {
                    isf_path: isf_path.clone(),
                    inputs: Default::default(),
                };
                true
            } else {
                project.layers.push(VisualLayer {
                    id: layer_id.clone(),
                    name: layer_id.clone(),
                    enabled: true,
                    opacity: 1.0,
                    blend_mode: BlendMode::Normal,
                    camera: CameraRig::default(),
                    source: LayerSource::IsfShader {
                        isf_path: isf_path.clone(),
                        inputs: Default::default(),
                    },
                    manifest: Default::default(),
                });
                true
            }
        }

        VisualCommand::UpsertBinding { binding } => {
            let path = format!("scene.binding.{}", binding.id);
            let finite_range = binding.range.0.is_finite()
                && binding.range.1.is_finite()
                && match binding.curve {
                    crate::model::MappingCurve::Linear | crate::model::MappingCurve::Smoothstep => {
                        true
                    }
                    crate::model::MappingCurve::Exp { power } => power.is_finite(),
                    crate::model::MappingCurve::AttackRelease {
                        attack_ms,
                        release_ms,
                    } => attack_ms.is_finite() && release_ms.is_finite(),
                };
            if !finite_range
                || !check_lock(project, actor, &path, false, &mut events)
                || !check_lock(project, actor, &binding.target_path, false, &mut events)
            {
                false
            } else {
                if let Some(ex) = project.bindings.iter_mut().find(|b| b.id == binding.id) {
                    *ex = binding.clone();
                } else {
                    project.bindings.push(binding.clone());
                }
                true
            }
        }

        VisualCommand::RemoveBinding { binding_id } => {
            let target_opt = project
                .bindings
                .iter()
                .find(|b| b.id == *binding_id)
                .map(|b| b.target_path.clone());
            let path = format!("scene.binding.{binding_id}");
            if !check_lock(project, actor, &path, false, &mut events)
                || target_opt
                    .as_deref()
                    .is_some_and(|t| !check_lock(project, actor, t, false, &mut events))
            {
                false
            } else {
                let before = project.bindings.len();
                project.bindings.retain(|b| b.id != *binding_id);
                project.bindings.len() != before
            }
        }

        VisualCommand::SetCamera { layer_id, camera } => {
            let path = format!("scene.layer.{layer_id}.camera");
            if !camera_is_finite(camera) || !check_lock(project, actor, &path, false, &mut events) {
                false
            } else if let Some(l) = project.layers.iter_mut().find(|x| x.id == *layer_id) {
                l.camera = camera.clone();
                true
            } else {
                false
            }
        }

        VisualCommand::UpsertMacroCue { cue } => {
            if !cue.param_targets.values().all(VisualValue::is_finite_value) {
                false
            } else {
                project.macro_cues.insert(cue.name.clone(), cue.clone());
                true
            }
        }

        VisualCommand::TriggerMacroCue { cue_name } => {
            if let Some(cue) = project.macro_cues.get(cue_name).cloned() {
                for (p, v) in &cue.param_targets {
                    if check_lock(project, actor, p, false, &mut events) {
                        let _ = apply_param_path(project, p, v);
                    }
                }
                project.active_cue = Some(cue_name.clone());
                true
            } else {
                false
            }
        }

        VisualCommand::LinkAudio {
            audio_project_id,
            audio_source,
        } => {
            project.linked_audio_project = audio_project_id.clone();
            project.linked_audio_source = audio_source.clone();
            true
        }

        VisualCommand::SetSafetyPolicy { policy } => {
            let mut safe = policy.clone();
            safe.enforce_safe_bounds();
            project.safety = safe;
            true
        }

        VisualCommand::SetDmxFixture { fixture } => {
            if let Some(ex) = project.dmx_fixtures.iter_mut().find(|f| f.id == fixture.id) {
                *ex = fixture.clone();
            } else {
                project.dmx_fixtures.push(fixture.clone());
            }
            true
        }
    };

    if applied {
        project.updated_at = now_iso();
    }
    VisualCommandOutcome {
        applied,
        summary: if applied {
            "ok".to_string()
        } else {
            "command rejected or target not found".to_string()
        },
        events,
    }
}

/// Apply a canonical parameter path (`scene.layer.<id>.uniform.<name>` or `scene.layer.<id>.opacity`).
pub fn apply_param_path(project: &mut VisualProject, path: &str, value: &VisualValue) -> bool {
    if !value.is_finite_value() {
        return false;
    }
    let parts: Vec<&str> = path.split('.').collect();
    if parts.len() >= 4 && parts[0] == "scene" && parts[1] == "layer" {
        let lid = parts[2];
        let Some(layer) = project.layers.iter_mut().find(|l| l.id == lid) else {
            return false;
        };
        if parts.len() == 4 && parts[3] == "opacity" {
            if let Some(v) = value.as_f32() {
                layer.opacity = v.clamp(0.0, 1.0);
                return true;
            }
            return false;
        }
        if parts.len() == 4 && parts[3] == "enabled" {
            if let VisualValue::Bool(b) = value {
                layer.enabled = *b;
                return true;
            }
            return false;
        }
        if parts.len() == 5 && (parts[3] == "uniform" || parts[3] == "input") {
            let uname = parts[4].to_string();
            match &mut layer.source {
                LayerSource::LiveWgsl { uniforms, .. }
                | LayerSource::BuiltinPreset { uniforms, .. } => {
                    uniforms.insert(uname, value.clone());
                    return true;
                }
                LayerSource::IsfShader { inputs, .. } => {
                    inputs.insert(uname, value.clone());
                    return true;
                }
                _ => return false,
            }
        }
    }
    false
}
