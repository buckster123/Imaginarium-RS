//! Durable filesystem project store under `{data_home}/audio-forge/projects/{id}/`
//! with atomic checkpoints, rollback, and append-only `DuplexEvent` inbox draining.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::Context;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::command::{apply_command, AudioCommand, CommandOutcome};
use crate::types::{Actor, AudioProject, CheckpointMeta, DuplexEvent};

const MAX_CHECKPOINTS_PER_PROJECT: usize = 64;

fn project_mutex(project_key: &str) -> Arc<Mutex<()>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let map_mtx = REGISTRY.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_mtx.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(project_key.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub bpm: f64,
    pub track_count: usize,
    pub pattern_count: usize,
    pub sample_count: usize,
    pub lock_count: usize,
    pub updated_at: chrono::DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct AudioForgeStore {
    root: PathBuf,
}

impl AudioForgeStore {
    pub fn open(root: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("projects"))
            .with_context(|| format!("create audio-forge root {}", root.display()))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn project_dir(&self, project_id: &str) -> anyhow::Result<PathBuf> {
        validate_safe_id(project_id)?;
        Ok(self.root.join("projects").join(project_id))
    }

    pub fn create_project(
        &self,
        name: &str,
        bpm: f64,
        key_hint: Option<String>,
        seed: Option<u64>,
    ) -> anyhow::Result<AudioProject> {
        let id = Ulid::new().to_string();
        let proj_seed = seed.unwrap_or(0xC457_0B42_0001);
        let mut proj = AudioProject::new(&id, name.trim(), bpm, proj_seed);
        proj.key_hint = key_hint;
        let dir = self.project_dir(&id)?;
        fs::create_dir_all(dir.join("checkpoints"))?;
        fs::create_dir_all(dir.join("samples"))?;
        self.save_project(&proj)?;
        Ok(proj)
    }

    pub fn load_project(&self, project_id: &str) -> anyhow::Result<AudioProject> {
        let path = self.project_dir(project_id)?.join("project.json");
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("audio-forge project not found: {project_id}"))?;
        serde_json::from_str(&raw).context("deserialize audio-forge project.json")
    }

    fn lock_project(&self, project_id: &str) -> anyhow::Result<Arc<Mutex<()>>> {
        let dir = self.project_dir(project_id)?;
        Ok(project_mutex(&dir.to_string_lossy()))
    }

    pub fn save_project(&self, project: &AudioProject) -> anyhow::Result<()> {
        let dir = self.project_dir(&project.id)?;
        fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("project.json.{}.tmp", Ulid::new()));
        let dst = dir.join("project.json");
        let bytes = serde_json::to_vec_pretty(project)?;
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &dst)?;
        Ok(())
    }

    pub fn list_projects(&self) -> anyhow::Result<Vec<ProjectSummary>> {
        let mut out = Vec::new();
        let dir = self.root.join("projects");
        if !dir.exists() {
            return Ok(out);
        }
        for entry in fs::read_dir(&dir)?.flatten() {
            let p = entry.path().join("project.json");
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(proj) = serde_json::from_str::<AudioProject>(&raw) {
                    out.push(ProjectSummary {
                        bpm: proj.bpm_at(0.0),
                        track_count: proj.tracks.len(),
                        pattern_count: proj.patterns.len(),
                        sample_count: proj.sample_vault.len(),
                        lock_count: proj.locks.len(),
                        id: proj.id,
                        name: proj.name,
                        updated_at: proj.updated_at,
                    });
                }
            }
        }
        out.sort_by_key(|b| std::cmp::Reverse(b.updated_at));
        Ok(out)
    }

    /// Apply one or more commands through the unified full-duplex bus, persist updated
    /// `project.json`, and append any emitted `DuplexEvent`s to `events.jsonl`.
    pub fn apply_commands(
        &self,
        project_id: &str,
        actor: Actor,
        commands: Vec<AudioCommand>,
    ) -> anyhow::Result<(AudioProject, Vec<CommandOutcome>)> {
        let mtx = self.lock_project(project_id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        let mut project = self.load_project(project_id)?;
        let mut outcomes = Vec::with_capacity(commands.len());
        let mut all_events = Vec::new();
        for cmd in commands {
            let outcome = apply_command(&mut project, actor, cmd)?;
            all_events.extend(outcome.events.clone());
            outcomes.push(outcome);
        }
        self.save_project(&project)?;
        self.append_events(project_id, &all_events)?;
        Ok((project, outcomes))
    }

    pub fn create_checkpoint(
        &self,
        project_id: &str,
        label: &str,
    ) -> anyhow::Result<CheckpointMeta> {
        let mtx = self.lock_project(project_id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        let proj = self.load_project(project_id)?;
        let dir = self.project_dir(project_id)?.join("checkpoints");
        fs::create_dir_all(&dir)?;
        let chk_id = format!("chk_{}", Ulid::new());
        let meta = CheckpointMeta {
            checkpoint_id: chk_id.clone(),
            label: label.trim().to_string(),
            created_at: Utc::now(),
            track_count: proj.tracks.len(),
            pattern_count: proj.patterns.len(),
        };
        let payload = serde_json::json!({
            "meta": meta,
            "project": proj,
        });
        let tmp = dir.join(format!("{chk_id}.json.tmp"));
        let dst = dir.join(format!("{chk_id}.json"));
        fs::write(&tmp, serde_json::to_vec_pretty(&payload)?)?;
        fs::rename(&tmp, &dst)?;
        // Prune oldest checkpoints beyond MAX_CHECKPOINTS_PER_PROJECT.
        if let Ok(all) = self.list_checkpoints(project_id) {
            for stale in all.into_iter().skip(MAX_CHECKPOINTS_PER_PROJECT) {
                let _ = fs::remove_file(dir.join(format!("{}.json", stale.checkpoint_id)));
            }
        }
        self.append_events(
            project_id,
            &[DuplexEvent::CheckpointCreated {
                at: Utc::now(),
                checkpoint_id: chk_id,
                label: meta.label.clone(),
            }],
        )?;
        Ok(meta)
    }

    pub fn list_checkpoints(&self, project_id: &str) -> anyhow::Result<Vec<CheckpointMeta>> {
        let dir = self.project_dir(project_id)?.join("checkpoints");
        let mut out = Vec::new();
        if !dir.exists() {
            return Ok(out);
        }
        for entry in fs::read_dir(&dir)?.flatten() {
            if let Ok(raw) = fs::read_to_string(entry.path()) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(meta_v) = val.get("meta") {
                        if let Ok(meta) = serde_json::from_value::<CheckpointMeta>(meta_v.clone()) {
                            out.push(meta);
                        }
                    }
                }
            }
        }
        out.sort_by_key(|b| std::cmp::Reverse(b.created_at));
        Ok(out)
    }

    pub fn rollback_checkpoint(
        &self,
        project_id: &str,
        checkpoint_id: &str,
    ) -> anyhow::Result<AudioProject> {
        let mtx = self.lock_project(project_id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        validate_safe_id(checkpoint_id)?;
        let path = self
            .project_dir(project_id)?
            .join("checkpoints")
            .join(format!("{checkpoint_id}.json"));
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("checkpoint not found: {checkpoint_id}"))?;
        let val: serde_json::Value = serde_json::from_str(&raw)?;
        let mut restored: AudioProject = serde_json::from_value(
            val.get("project")
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("malformed checkpoint file"))?,
        )?;
        restored.updated_at = Utc::now();
        self.save_project(&restored)?;
        self.append_events(
            project_id,
            &[DuplexEvent::CheckpointRolledBack {
                at: Utc::now(),
                checkpoint_id: checkpoint_id.to_string(),
            }],
        )?;
        Ok(restored)
    }

    pub fn append_events(&self, project_id: &str, events: &[DuplexEvent]) -> anyhow::Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        let path = self.project_dir(project_id)?.join("events.jsonl");
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        for ev in events {
            writeln!(file, "{}", serde_json::to_string(ev)?)?;
        }
        Ok(())
    }

    /// Read `DuplexEvent`s from the project inbox. When `unread_only` is `true`, returns
    /// only events emitted since the last `mark_read` cursor; when `mark_read` is `true`,
    /// advances the cursor to the current tail.
    pub fn read_events(
        &self,
        project_id: &str,
        unread_only: bool,
        mark_read: bool,
    ) -> anyhow::Result<Vec<DuplexEvent>> {
        let mtx = self.lock_project(project_id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.project_dir(project_id)?;
        let ev_path = dir.join("events.jsonl");
        let cursor_path = dir.join("events_cursor.txt");
        if !ev_path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&ev_path)?;
        let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        let cursor: usize = if unread_only {
            fs::read_to_string(&cursor_path)
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0)
        } else {
            0
        };
        let mut out = Vec::new();
        for line in lines.iter().skip(cursor) {
            if let Ok(ev) = serde_json::from_str::<DuplexEvent>(line) {
                out.push(ev);
            }
        }
        if mark_read {
            fs::write(&cursor_path, lines.len().to_string())?;
        }
        Ok(out)
    }
}

fn validate_safe_id(id: &str) -> anyhow::Result<()> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        anyhow::bail!("invalid audio-forge identifier: {id:?}");
    }
    Ok(())
}
