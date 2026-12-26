//! Durable JSON persistence, atomic checkpoints, and full-duplex event inbox
//! for Visual Forge projects (`{data_home}/visual-forge/projects/{id}/`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::{VisualDuplexEvent, VisualProject};

const MAX_VISUAL_CHECKPOINTS: usize = 64;

fn visual_project_mutex(project_key: &str) -> Arc<Mutex<()>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let map_mtx = REGISTRY.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_mtx.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(project_key.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualCheckpointMeta {
    pub checkpoint_id: String,
    pub label: String,
    pub created_at: String,
    pub layer_count: usize,
    pub binding_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EventInbox {
    #[serde(default)]
    read_cursor: usize,
    #[serde(default)]
    events: Vec<VisualDuplexEvent>,
}

/// Filesystem store rooted at `{data_home}/visual-forge`.
#[derive(Debug, Clone)]
pub struct VisualForgeStore {
    root: PathBuf,
}

impl VisualForgeStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(root.join("projects"))
            .with_context(|| format!("create visual-forge store dir {}", root.display()))?;
        Ok(Self { root })
    }

    fn project_dir(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            bail!("invalid visual project_id: {id}");
        }
        Ok(self.root.join("projects").join(id))
    }

    fn lock_project(&self, id: &str) -> Result<Arc<Mutex<()>>> {
        let dir = self.project_dir(id)?;
        Ok(visual_project_mutex(&dir.to_string_lossy()))
    }

    pub fn save_project(&self, project: &VisualProject) -> Result<()> {
        let dir = self.project_dir(&project.id)?;
        fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("project.json.{}.tmp", ulid::Ulid::new()));
        let dst = dir.join("project.json");
        fs::write(&tmp, serde_json::to_vec_pretty(project)?)?;
        fs::rename(&tmp, &dst)?;
        Ok(())
    }

    pub fn load_project(&self, id: &str) -> Result<VisualProject> {
        let p = self.project_dir(id)?.join("project.json");
        let bytes = fs::read(&p).with_context(|| format!("visual project '{id}' not found"))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn list_projects(&self) -> Result<Vec<VisualProject>> {
        let mut out = Vec::new();
        let dir = self.root.join("projects");
        if !dir.exists() {
            return Ok(out);
        }
        for entry in fs::read_dir(&dir)? {
            let p = entry?.path().join("project.json");
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    if let Ok(proj) = serde_json::from_slice::<VisualProject>(&bytes) {
                        out.push(proj);
                    }
                }
            }
        }
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(out)
    }

    pub fn create_checkpoint(
        &self,
        project: &VisualProject,
        label: impl Into<String>,
    ) -> Result<VisualCheckpointMeta> {
        let mtx = self.lock_project(&project.id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        let cdir = self.project_dir(&project.id)?.join("checkpoints");
        fs::create_dir_all(&cdir)?;
        let checkpoint_id = format!("vchk_{}", ulid::Ulid::new());
        let label = label.into();
        let meta = VisualCheckpointMeta {
            checkpoint_id: checkpoint_id.clone(),
            label: label.clone(),
            created_at: chrono::Utc::now().to_rfc3339(),
            layer_count: project.layers.len(),
            binding_count: project.bindings.len(),
        };
        let p_tmp = cdir.join(format!("{checkpoint_id}.json.tmp"));
        let p_dst = cdir.join(format!("{checkpoint_id}.json"));
        fs::write(&p_tmp, serde_json::to_vec_pretty(project)?)?;
        fs::rename(&p_tmp, &p_dst)?;
        let m_tmp = cdir.join(format!("{checkpoint_id}.meta.json.tmp"));
        let m_dst = cdir.join(format!("{checkpoint_id}.meta.json"));
        fs::write(&m_tmp, serde_json::to_vec_pretty(&meta)?)?;
        fs::rename(&m_tmp, &m_dst)?;
        if let Ok(all) = self.list_checkpoints(&project.id) {
            for stale in all.into_iter().skip(MAX_VISUAL_CHECKPOINTS) {
                let _ = fs::remove_file(cdir.join(format!("{}.json", stale.checkpoint_id)));
                let _ = fs::remove_file(cdir.join(format!("{}.meta.json", stale.checkpoint_id)));
            }
        }
        self.append_events_unlocked(
            &project.id,
            &[VisualDuplexEvent::CheckpointCreated {
                at: meta.created_at.clone(),
                checkpoint_id,
                label,
            }],
        )?;
        Ok(meta)
    }

    pub fn list_checkpoints(&self, project_id: &str) -> Result<Vec<VisualCheckpointMeta>> {
        let cdir = self.project_dir(project_id)?.join("checkpoints");
        let mut out = Vec::new();
        if !cdir.exists() {
            return Ok(out);
        }
        for entry in fs::read_dir(&cdir)? {
            let path = entry?.path();
            if path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.ends_with(".meta.json"))
            {
                if let Ok(bytes) = fs::read(&path) {
                    if let Ok(meta) = serde_json::from_slice::<VisualCheckpointMeta>(&bytes) {
                        out.push(meta);
                    }
                }
            }
        }
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(out)
    }

    pub fn rollback_checkpoint(
        &self,
        project_id: &str,
        checkpoint_id: &str,
    ) -> Result<VisualProject> {
        let mtx = self.lock_project(project_id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        if !checkpoint_id.starts_with("vchk_")
            || !checkpoint_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            bail!("invalid visual checkpoint_id: {checkpoint_id}");
        }
        let path = self
            .project_dir(project_id)?
            .join("checkpoints")
            .join(format!("{checkpoint_id}.json"));
        let bytes =
            fs::read(&path).with_context(|| format!("checkpoint '{checkpoint_id}' not found"))?;
        let mut proj: VisualProject = serde_json::from_slice(&bytes)?;
        proj.updated_at = chrono::Utc::now().to_rfc3339();
        self.save_project(&proj)?;
        Ok(proj)
    }

    pub fn append_events(&self, project_id: &str, new_events: &[VisualDuplexEvent]) -> Result<()> {
        if new_events.is_empty() {
            return Ok(());
        }
        let mtx = self.lock_project(project_id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        self.append_events_unlocked(project_id, new_events)
    }

    fn append_events_unlocked(
        &self,
        project_id: &str,
        new_events: &[VisualDuplexEvent],
    ) -> Result<()> {
        if new_events.is_empty() {
            return Ok(());
        }
        let dir = self.project_dir(project_id)?;
        fs::create_dir_all(&dir)?;
        let path = dir.join("events.json");
        let mut inbox = if path.is_file() {
            serde_json::from_slice::<EventInbox>(&fs::read(&path)?).unwrap_or(EventInbox {
                read_cursor: 0,
                events: Vec::new(),
            })
        } else {
            EventInbox {
                read_cursor: 0,
                events: Vec::new(),
            }
        };
        inbox.events.extend(new_events.iter().cloned());
        if inbox.events.len() > 512 {
            let drop_n = inbox.events.len() - 512;
            inbox.events.drain(0..drop_n);
            inbox.read_cursor = inbox.read_cursor.saturating_sub(drop_n);
        }
        let tmp = dir.join(format!("events.json.{}.tmp", ulid::Ulid::new()));
        fs::write(&tmp, serde_json::to_vec_pretty(&inbox)?)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn read_events(
        &self,
        project_id: &str,
        unread_only: bool,
        mark_read: bool,
    ) -> Result<Vec<VisualDuplexEvent>> {
        let mtx = self.lock_project(project_id)?;
        let _guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.project_dir(project_id)?;
        let path = dir.join("events.json");
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let mut inbox: EventInbox = serde_json::from_slice(&fs::read(&path)?)?;
        let out = if unread_only {
            inbox
                .events
                .get(inbox.read_cursor..)
                .unwrap_or(&[])
                .to_vec()
        } else {
            inbox.events.clone()
        };
        if mark_read {
            inbox.read_cursor = inbox.events.len();
            let tmp = dir.join(format!("events.json.{}.tmp", ulid::Ulid::new()));
            fs::write(&tmp, serde_json::to_vec_pretty(&inbox)?)?;
            fs::rename(&tmp, &path)?;
        }
        Ok(out)
    }
}
