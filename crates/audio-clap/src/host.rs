//! Safe, deterministic offline CLAP host (`clack-host`) implementing `audio_core::UniversalSynth`,
//! JSON parameter schema introspection (`PluginParams`), and base64 `PluginState` save/restore.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc::{self, SyncSender};
use std::thread::JoinHandle;

use anyhow::{anyhow, Result};
use audio_core::{ControlSpec, ControlValue, InstrumentManifest, ProbeSpec, UniversalSynth};
use base64::Engine as _;
use clack_extensions::params::{
    HostParams, HostParamsImplMainThread, HostParamsImplShared, ParamClearFlags, ParamInfoBuffer,
    ParamInfoFlags, ParamRescanFlags, PluginParams,
};
use clack_extensions::state::{HostState, HostStateImpl, PluginState};
use clack_host::events::event_types::{NoteOffEvent, NoteOnEvent, ParamValueEvent};
use clack_host::events::Match;
use clack_host::prelude::*;
use serde::{Deserialize, Serialize};

const MAX_CLAP_FRAMES: u32 = 4096;

// ---------------------------------------------------------------------------
// Minimal Host Handler Implementation
// ---------------------------------------------------------------------------

struct ForgeClapShared;

impl<'a> SharedHandler<'a> for ForgeClapShared {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {}
}

impl HostParamsImplShared for ForgeClapShared {
    fn request_flush(&self) {}
}

struct ForgeClapMainThread;

impl<'a> MainThreadHandler<'a> for ForgeClapMainThread {}

impl HostParamsImplMainThread for ForgeClapMainThread {
    fn rescan(&self, _flags: ParamRescanFlags) {}
    fn clear(&self, _param_id: ClapId, _flags: ParamClearFlags) {}
}

impl HostStateImpl for ForgeClapMainThread {
    fn mark_dirty(&self) {}
}

struct ForgeClapHost;

impl HostHandlers for ForgeClapHost {
    type Shared<'a> = ForgeClapShared;
    type MainThread<'a> = ForgeClapMainThread;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &Self::Shared<'_>) {
        builder.register::<HostParams>();
        builder.register::<HostState>();
    }
}

fn forge_host_info() -> Result<HostInfo> {
    HostInfo::new(
        "Imaginarium Audio Forge",
        "Imaginarium-RS",
        "https://github.com/buckster123/Imaginarium-RS",
        env!("CARGO_PKG_VERSION"),
    )
    .map_err(|e| anyhow!("invalid CLAP HostInfo: {e}"))
}

// ---------------------------------------------------------------------------
// JSON Parameter Introspection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClapParamInfo {
    pub id: u32,
    pub slug: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub module: String,
    pub min_value: f64,
    pub max_value: f64,
    pub default_value: f64,
    pub current_value: f64,
    pub is_stepped: bool,
    pub is_enum: bool,
    pub is_automatable: bool,
    pub is_readonly: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formatted_default: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClapInspectResult {
    pub plugin_path: String,
    pub plugin_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub has_params: bool,
    pub has_state: bool,
    pub params: Vec<ClapParamInfo>,
    pub manifest: InstrumentManifest,
}

fn slugify_param(name: &str, id: u32) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_us = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_us = false;
        } else if !last_us && !out.is_empty() {
            out.push('_');
            last_us = true;
        }
    }
    let trimmed = out.trim_end_matches('_');
    if trimmed.is_empty() {
        format!("param_{id}")
    } else {
        trimmed.to_string()
    }
}

fn read_params_from_instance(
    instance: &mut PluginInstance<ForgeClapHost>,
) -> (bool, Vec<ClapParamInfo>) {
    let handle = instance.plugin_handle();
    let Some(params_ext) = handle.get_extension::<PluginParams>() else {
        return (false, Vec::new());
    };
    let count = params_ext.count(&handle);
    let mut out = Vec::with_capacity(count as usize);
    let mut info_buf = ParamInfoBuffer::new();
    let mut text_buf = [0u8; 128];
    let mut seen_slugs: BTreeMap<String, usize> = BTreeMap::new();

    for idx in 0..count {
        let Some(info) = params_ext.get_info(&handle, idx, &mut info_buf) else {
            continue;
        };
        let raw_id = info.id.get();
        let name = String::from_utf8_lossy(info.name).trim().to_string();
        let module = String::from_utf8_lossy(info.module).trim().to_string();
        let current = params_ext
            .get_value(&handle, info.id)
            .unwrap_or(info.default_value);
        let formatted_default = params_ext
            .value_to_text(&handle, info.id, info.default_value, &mut text_buf)
            .ok()
            .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
            .filter(|s| !s.is_empty());

        let base_slug = slugify_param(&name, raw_id);
        let slug = match seen_slugs.get_mut(&base_slug) {
            Some(n) => {
                *n += 1;
                format!("{base_slug}_{raw_id}")
            }
            None => {
                seen_slugs.insert(base_slug.clone(), 1);
                base_slug
            }
        };

        out.push(ClapParamInfo {
            id: raw_id,
            slug,
            name,
            module,
            min_value: info.min_value,
            max_value: info.max_value,
            default_value: info.default_value,
            current_value: current,
            is_stepped: info.flags.contains(ParamInfoFlags::IS_STEPPED),
            is_enum: info.flags.contains(ParamInfoFlags::IS_ENUM),
            is_automatable: info.flags.contains(ParamInfoFlags::IS_AUTOMATABLE),
            is_readonly: info.flags.contains(ParamInfoFlags::IS_READONLY),
            formatted_default,
        });
    }
    (true, out)
}

fn build_manifest_from_clap(
    plugin_id: &str,
    display_name: &str,
    params: &[ClapParamInfo],
) -> InstrumentManifest {
    let controls = params
        .iter()
        .filter(|p| !p.is_readonly)
        .map(|p| ControlSpec {
            id: p.slug.clone(),
            label: p.name.clone(),
            group: if p.module.is_empty() {
                "CLAP".into()
            } else {
                p.module.clone()
            },
            default: ControlValue::Float {
                value: p.default_value,
            },
            min: Some(p.min_value),
            max: Some(p.max_value),
            unit: None,
            variants: Vec::new(),
        })
        .collect();
    InstrumentManifest {
        id: plugin_id.to_string(),
        display_name: display_name.to_string(),
        category: "clap_plugin".into(),
        max_polyphony: 16,
        controls,
        macros: Vec::new(),
        probes: vec![ProbeSpec {
            id: "output_rms".into(),
            label: "Output RMS".into(),
            unit: "lin".into(),
            channels: 1,
        }],
    }
}

/// Inspect a CLAP plugin's metadata, parameter schema, and `InstrumentManifest`
/// from an already-loaded `PluginEntry` (used for both disk `.clap` and in-process tests).
pub fn inspect_entry_params(
    entry: &PluginEntry,
    plugin_path: &str,
    plugin_id: &str,
) -> Result<ClapInspectResult> {
    let host_info = forge_host_info()?;
    let factory = entry
        .get_plugin_factory()
        .ok_or_else(|| anyhow!("CLAP entry has no plugin factory"))?;
    let desc = factory
        .plugin_descriptors()
        .find(|d| d.id().and_then(|c| c.to_str().ok()) == Some(plugin_id))
        .ok_or_else(|| anyhow!("CLAP plugin_id '{plugin_id}' not found in {plugin_path}"))?;

    let name = desc
        .name()
        .and_then(|c| c.to_str().ok())
        .unwrap_or(plugin_id)
        .to_string();
    let vendor = desc
        .vendor()
        .and_then(|c| c.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let version = desc
        .version()
        .and_then(|c| c.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let cid = CString::new(plugin_id).map_err(|_| anyhow!("invalid plugin_id with NUL byte"))?;
    let mut instance = PluginInstance::<ForgeClapHost>::new(
        |_| ForgeClapShared,
        |_| ForgeClapMainThread,
        entry,
        &cid,
        &host_info,
    )
    .map_err(|e| anyhow!("failed to instantiate CLAP plugin '{plugin_id}': {e}"))?;

    let has_state = instance
        .plugin_handle()
        .get_extension::<PluginState>()
        .is_some();
    let (has_params, params) = read_params_from_instance(&mut instance);
    let manifest = build_manifest_from_clap(plugin_id, &name, &params);

    Ok(ClapInspectResult {
        plugin_path: plugin_path.to_string(),
        plugin_id: plugin_id.to_string(),
        name,
        vendor,
        version,
        has_params,
        has_state,
        params,
        manifest,
    })
}

/// Inspect a `.clap` file on disk for its JSON parameter schema and `InstrumentManifest`.
pub fn inspect_clap_plugin_params(
    plugin_path: &Path,
    plugin_id: &str,
) -> Result<ClapInspectResult> {
    // SAFETY: Loading a CLAP shared library via clack-host.
    let entry = unsafe { PluginEntry::load(plugin_path) }
        .map_err(|e| anyhow!("failed to load CLAP entry {}: {e}", plugin_path.display()))?;
    inspect_entry_params(&entry, &plugin_path.display().to_string(), plugin_id)
}

// ---------------------------------------------------------------------------
// Deterministic Offline CLAP Block Host (Safe Single-Thread Worker)
// ---------------------------------------------------------------------------

enum ClapWorkerCmd {
    NoteOn {
        note: u8,
        velocity: f32,
        note_id: u32,
    },
    NoteOff {
        note: u8,
    },
    SetParam {
        id: ClapId,
        value: f64,
    },
    ProcessBlock {
        frames: usize,
        reply: SyncSender<(Vec<f32>, Vec<f32>, f32)>,
    },
    SaveState {
        reply: SyncSender<Result<String>>,
    },
    LoadState {
        b64: String,
        reply: SyncSender<Result<()>>,
    },
    GetParamValue {
        id: ClapId,
        reply: SyncSender<Option<f64>>,
    },
    Reset,
    Shutdown,
}

/// Safe `Send` offline CLAP synthesizer host implementing `audio_core::UniversalSynth`.
///
/// Hosts the `!Send` `clack_host::PluginInstance` inside a dedicated single-thread worker
/// with synchronous lock-step block rendering, so every offline bounce is 100% deterministic
/// and requires zero `unsafe impl Send`.
pub struct ClapSynthHost {
    tx: SyncSender<ClapWorkerCmd>,
    worker: Option<JoinHandle<()>>,
    manifest: InstrumentManifest,
    param_lookup: BTreeMap<String, ClapId>,
    params: Vec<ClapParamInfo>,
    next_note_id: u32,
    last_rms: f32,
}

impl ClapSynthHost {
    /// Load a `.clap` bundle from disk and instantiate `plugin_id` ready for offline rendering.
    pub fn from_file(
        plugin_path: &Path,
        plugin_id: &str,
        state_b64: Option<&str>,
        initial_params: &BTreeMap<String, f64>,
    ) -> Result<Self> {
        // SAFETY: Loading an external CLAP shared library via clack-host.
        let entry = unsafe { PluginEntry::load(plugin_path) }
            .map_err(|e| anyhow!("failed to load CLAP entry {}: {e}", plugin_path.display()))?;
        Self::from_entry(
            entry,
            &plugin_path.display().to_string(),
            plugin_id,
            state_b64,
            initial_params,
        )
    }

    /// Instantiate a CLAP plugin from an already-loaded `PluginEntry` (disk or in-process).
    pub fn from_entry(
        entry: PluginEntry,
        plugin_path: &str,
        plugin_id: &str,
        state_b64: Option<&str>,
        initial_params: &BTreeMap<String, f64>,
    ) -> Result<Self> {
        let plugin_path_owned = plugin_path.to_string();
        let plugin_id_owned = plugin_id.to_string();
        let state_owned = state_b64.map(str::to_string);
        let init_params_owned = initial_params.clone();

        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<ClapWorkerCmd>(64);
        let (init_tx, init_rx) =
            mpsc::sync_channel::<Result<(InstrumentManifest, Vec<ClapParamInfo>)>>(1);

        let worker = std::thread::Builder::new()
            .name(format!("clap-host-{plugin_id_owned}"))
            .spawn(move || {
                run_clap_worker(
                    entry,
                    &plugin_path_owned,
                    &plugin_id_owned,
                    state_owned.as_deref(),
                    &init_params_owned,
                    init_tx,
                    cmd_rx,
                );
            })
            .map_err(|e| anyhow!("failed to spawn CLAP worker thread: {e}"))?;

        let (manifest, params) = init_rx
            .recv()
            .map_err(|_| anyhow!("CLAP worker thread terminated during init"))??;

        let mut param_lookup = BTreeMap::new();
        for p in &params {
            if let Some(cid) = ClapId::from_raw(p.id) {
                param_lookup.insert(p.slug.clone(), cid);
                param_lookup.insert(p.name.to_ascii_lowercase(), cid);
                param_lookup.insert(p.id.to_string(), cid);
                param_lookup.insert(format!("param_{}", p.id), cid);
            }
        }

        Ok(Self {
            tx: cmd_tx,
            worker: Some(worker),
            manifest,
            param_lookup,
            params,
            next_note_id: 1,
            last_rms: 0.0,
        })
    }

    /// Return the discovered CLAP parameter schema list.
    pub fn params(&self) -> &[ClapParamInfo] {
        &self.params
    }

    /// Save the hosted plugin's opaque binary state as a base64 string (via `PluginState::save`).
    pub fn save_state_b64(&self) -> Result<String> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .send(ClapWorkerCmd::SaveState { reply: tx })
            .map_err(|_| anyhow!("CLAP worker channel closed"))?;
        rx.recv()
            .map_err(|_| anyhow!("CLAP worker closed during save_state"))?
    }

    /// Restore a previously saved base64 state blob (via `PluginState::load`).
    pub fn load_state_b64(&self, b64: &str) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .send(ClapWorkerCmd::LoadState {
                b64: b64.to_string(),
                reply: tx,
            })
            .map_err(|_| anyhow!("CLAP worker channel closed"))?;
        rx.recv()
            .map_err(|_| anyhow!("CLAP worker closed during load_state"))?
    }

    /// Read the current plain value of a parameter by slug, name, or numeric ID.
    pub fn get_param_value(&self, id: &str) -> Option<f64> {
        let cid = self.resolve_param_id(id)?;
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .send(ClapWorkerCmd::GetParamValue { id: cid, reply: tx })
            .ok()?;
        rx.recv().ok().flatten()
    }

    fn resolve_param_id(&self, key: &str) -> Option<ClapId> {
        let k = key.trim();
        if let Some(&cid) = self.param_lookup.get(k) {
            return Some(cid);
        }
        let lower = k.to_ascii_lowercase();
        if let Some(&cid) = self.param_lookup.get(&lower) {
            return Some(cid);
        }
        if let Ok(raw) = lower.parse::<u32>() {
            return ClapId::from_raw(raw);
        }
        None
    }
}

impl Drop for ClapSynthHost {
    fn drop(&mut self) {
        let _ = self.tx.send(ClapWorkerCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl UniversalSynth for ClapSynthHost {
    fn manifest(&self) -> InstrumentManifest {
        self.manifest.clone()
    }

    fn set_param(&mut self, id: &str, value: &ControlValue) -> bool {
        let Some(cid) = self.resolve_param_id(id) else {
            return false;
        };
        let v = match value {
            ControlValue::Float { value } => *value,
            ControlValue::Bool { value } => {
                if *value {
                    1.0
                } else {
                    0.0
                }
            }
            ControlValue::Int { value } => *value as f64,
            ControlValue::Enum { variant } => variant.parse::<f64>().unwrap_or(0.0),
            ControlValue::Point2D { x, .. } => *x,
            ControlValue::Curve { points } => points.first().map(|p| p.1).unwrap_or(0.0),
            ControlValue::Matrix { data, .. } => {
                data.first().copied().map(f64::from).unwrap_or(0.0)
            }
        };
        if !v.is_finite() {
            return false;
        }
        self.tx
            .send(ClapWorkerCmd::SetParam { id: cid, value: v })
            .is_ok()
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        let nid = self.next_note_id;
        self.next_note_id = self.next_note_id.wrapping_add(1).max(1);
        let _ = self.tx.send(ClapWorkerCmd::NoteOn {
            note,
            velocity: velocity.clamp(0.0, 1.0),
            note_id: nid,
        });
    }

    fn note_off(&mut self, note: u8) {
        let _ = self.tx.send(ClapWorkerCmd::NoteOff { note });
    }

    fn process_block(&mut self, _sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let total = out_l.len().min(out_r.len());
        if total == 0 {
            return;
        }
        let max_chunk = MAX_CLAP_FRAMES as usize;
        let mut pos = 0usize;
        while pos < total {
            let chunk = max_chunk.min(total - pos);
            let (tx, rx) = mpsc::sync_channel(1);
            if self
                .tx
                .send(ClapWorkerCmd::ProcessBlock {
                    frames: chunk,
                    reply: tx,
                })
                .is_err()
            {
                out_l[pos..total].fill(0.0);
                out_r[pos..total].fill(0.0);
                return;
            }
            if let Ok((l, r, rms)) = rx.recv() {
                let n = chunk.min(l.len()).min(r.len());
                out_l[pos..pos + n].copy_from_slice(&l[..n]);
                out_r[pos..pos + n].copy_from_slice(&r[..n]);
                if n < chunk {
                    out_l[pos + n..pos + chunk].fill(0.0);
                    out_r[pos + n..pos + chunk].fill(0.0);
                }
                self.last_rms = rms;
            } else {
                out_l[pos..total].fill(0.0);
                out_r[pos..total].fill(0.0);
                return;
            }
            pos += chunk;
        }
    }

    fn read_probe(&self, id: &str) -> Option<Vec<f32>> {
        match id {
            "output_rms" => Some(vec![self.last_rms]),
            _ => None,
        }
    }

    fn reset(&mut self) {
        let _ = self.tx.send(ClapWorkerCmd::Reset);
        self.last_rms = 0.0;
    }
}

fn run_clap_worker(
    entry: PluginEntry,
    plugin_path: &str,
    plugin_id: &str,
    initial_state_b64: Option<&str>,
    initial_params: &BTreeMap<String, f64>,
    init_tx: SyncSender<Result<(InstrumentManifest, Vec<ClapParamInfo>)>>,
    cmd_rx: mpsc::Receiver<ClapWorkerCmd>,
) {
    let setup = (|| -> Result<(
        PluginInstance<ForgeClapHost>,
        InstrumentManifest,
        Vec<ClapParamInfo>,
    )> {
        let host_info = forge_host_info()?;
        let factory = entry
            .get_plugin_factory()
            .ok_or_else(|| anyhow!("CLAP entry has no plugin factory"))?;
        let desc = factory
            .plugin_descriptors()
            .find(|d| d.id().and_then(|c| c.to_str().ok()) == Some(plugin_id))
            .ok_or_else(|| anyhow!("CLAP plugin_id '{plugin_id}' not found in {plugin_path}"))?;
        let display_name = desc
            .name()
            .and_then(|c| c.to_str().ok())
            .unwrap_or(plugin_id)
            .to_string();

        let cid = CString::new(plugin_id).map_err(|_| anyhow!("invalid plugin_id"))?;
        let mut instance = PluginInstance::<ForgeClapHost>::new(
            |_| ForgeClapShared,
            |_| ForgeClapMainThread,
            &entry,
            &cid,
            &host_info,
        )
        .map_err(|e| anyhow!("failed to instantiate CLAP plugin '{plugin_id}': {e}"))?;

        if let Some(b64) = initial_state_b64 {
            if !b64.trim().is_empty() {
                let raw = base64::engine::general_purpose::STANDARD
                    .decode(b64.trim())
                    .map_err(|e| anyhow!("invalid CLAP state_b64: {e}"))?;
                let handle = instance.plugin_handle();
                if let Some(state_ext) = handle.get_extension::<PluginState>() {
                    let mut cursor = Cursor::new(raw);
                    state_ext
                        .load(&handle, &mut cursor)
                        .map_err(|e| anyhow!("CLAP PluginState::load failed: {e}"))?;
                }
            }
        }

        let (_has_params, params) = read_params_from_instance(&mut instance);
        let manifest = build_manifest_from_clap(plugin_id, &display_name, &params);
        Ok((instance, manifest, params))
    })();

    let (mut instance, manifest, params) = match setup {
        Ok(v) => v,
        Err(e) => {
            let _ = init_tx.send(Err(e));
            return;
        }
    };

    let audio_cfg = PluginAudioConfiguration {
        sample_rate: 48_000.0,
        min_frames_count: 1,
        max_frames_count: MAX_CLAP_FRAMES,
    };

    let stopped = match instance.activate(|_, _| (), audio_cfg) {
        Ok(proc) => proc,
        Err(e) => {
            let _ = init_tx.send(Err(anyhow!("CLAP plugin activate() failed: {e}")));
            return;
        }
    };

    let mut started_opt = match stopped.start_processing() {
        Ok(started) => Some(started),
        Err(e) => {
            let _ = init_tx.send(Err(anyhow!("CLAP start_processing() failed: {e}")));
            instance.deactivate(e.into_stopped_processor());
            return;
        }
    };

    // Queue initial parameter overrides (if provided) onto the very first block
    let mut pending_events = EventBuffer::new();
    let mut lookup: BTreeMap<String, ClapId> = BTreeMap::new();
    for p in &params {
        if let Some(cid) = ClapId::from_raw(p.id) {
            lookup.insert(p.slug.clone(), cid);
            lookup.insert(p.name.to_ascii_lowercase(), cid);
            lookup.insert(p.id.to_string(), cid);
            lookup.insert(format!("param_{}", p.id), cid);
        }
    }
    for (k, &v) in initial_params {
        let cid = lookup
            .get(k)
            .copied()
            .or_else(|| lookup.get(&k.to_ascii_lowercase()).copied())
            .or_else(|| k.parse::<u32>().ok().and_then(ClapId::from_raw));
        if let Some(cid) = cid {
            pending_events.push(&ParamValueEvent::new(0, cid, Pckn::match_all(), v));
        }
    }

    let _ = init_tx.send(Ok((manifest, params)));

    let mut output_events_buf = EventBuffer::new();
    let mut in_ports = AudioPorts::with_capacity(2, 1);
    let mut out_ports = AudioPorts::with_capacity(2, 1);
    let mut in_l = vec![0.0f32; MAX_CLAP_FRAMES as usize];
    let mut in_r = vec![0.0f32; MAX_CLAP_FRAMES as usize];
    let mut out_l = vec![0.0f32; MAX_CLAP_FRAMES as usize];
    let mut out_r = vec![0.0f32; MAX_CLAP_FRAMES as usize];
    let mut steady_time: u64 = 0;

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            ClapWorkerCmd::NoteOn {
                note,
                velocity,
                note_id,
            } => {
                let pckn = Pckn::new(0u16, 0u16, u16::from(note), note_id);
                pending_events.push(&NoteOnEvent::new(0, pckn, f64::from(velocity)));
            }
            ClapWorkerCmd::NoteOff { note } => {
                let pckn = Pckn::new(0u16, 0u16, u16::from(note), Match::All);
                pending_events.push(&NoteOffEvent::new(0, pckn, 0.0));
            }
            ClapWorkerCmd::SetParam { id, value } => {
                pending_events.push(&ParamValueEvent::new(0, id, Pckn::match_all(), value));
            }
            ClapWorkerCmd::ProcessBlock { frames, reply } => {
                let n = frames.min(MAX_CLAP_FRAMES as usize);
                in_l[..n].fill(0.0);
                in_r[..n].fill(0.0);
                out_l[..n].fill(0.0);
                out_r[..n].fill(0.0);
                output_events_buf.clear();

                let input_events = InputEvents::from_buffer(&pending_events);
                let mut output_events = OutputEvents::from_buffer(&mut output_events_buf);

                let in_audio = in_ports.with_input_buffers([AudioPortBuffer {
                    latency: 0,
                    channels: AudioPortBufferType::f32_input_only([
                        InputChannel::constant(&mut in_l[..n]),
                        InputChannel::constant(&mut in_r[..n]),
                    ]),
                }]);
                let mut out_audio = out_ports.with_output_buffers([AudioPortBuffer {
                    latency: 0,
                    channels: AudioPortBufferType::f32_output_only([
                        &mut out_l[..n],
                        &mut out_r[..n],
                    ]),
                }]);

                if let Some(started) = started_opt.as_mut() {
                    let _ = started.process(
                        &in_audio,
                        &mut out_audio,
                        &input_events,
                        &mut output_events,
                        Some(steady_time),
                        None,
                    );
                }
                pending_events.clear();
                steady_time = steady_time.saturating_add(n as u64);

                let mut sq = 0.0f64;
                for i in 0..n {
                    let l = if out_l[i].is_finite() { out_l[i] } else { 0.0 };
                    let r = if out_r[i].is_finite() { out_r[i] } else { 0.0 };
                    out_l[i] = l;
                    out_r[i] = r;
                    sq += f64::from(l) * f64::from(l) + f64::from(r) * f64::from(r);
                }
                let rms = (sq / (2.0 * n.max(1) as f64)).sqrt() as f32;
                let _ = reply.send((out_l[..n].to_vec(), out_r[..n].to_vec(), rms));
            }
            ClapWorkerCmd::SaveState { reply } => {
                if !pending_events.is_empty() {
                    if let Some(started) = started_opt.as_mut() {
                        output_events_buf.clear();
                        in_l[..1].fill(0.0);
                        in_r[..1].fill(0.0);
                        out_l[..1].fill(0.0);
                        out_r[..1].fill(0.0);
                        let input_events = InputEvents::from_buffer(&pending_events);
                        let mut output_events = OutputEvents::from_buffer(&mut output_events_buf);
                        let in_audio = in_ports.with_input_buffers([AudioPortBuffer {
                            latency: 0,
                            channels: AudioPortBufferType::f32_input_only([
                                InputChannel::constant(&mut in_l[..1]),
                                InputChannel::constant(&mut in_r[..1]),
                            ]),
                        }]);
                        let mut out_audio = out_ports.with_output_buffers([AudioPortBuffer {
                            latency: 0,
                            channels: AudioPortBufferType::f32_output_only([
                                &mut out_l[..1],
                                &mut out_r[..1],
                            ]),
                        }]);
                        let _ = started.process(
                            &in_audio,
                            &mut out_audio,
                            &input_events,
                            &mut output_events,
                            Some(steady_time),
                            None,
                        );
                        pending_events.clear();
                        steady_time = steady_time.saturating_add(1);
                    }
                }
                let res = (|| -> Result<String> {
                    let handle = instance.plugin_handle();
                    let state_ext = handle
                        .get_extension::<PluginState>()
                        .ok_or_else(|| anyhow!("CLAP plugin does not expose PluginState"))?;
                    let mut buf = Vec::new();
                    state_ext
                        .save(&handle, &mut buf)
                        .map_err(|e| anyhow!("CLAP PluginState::save failed: {e}"))?;
                    Ok(base64::engine::general_purpose::STANDARD.encode(buf))
                })();
                let _ = reply.send(res);
            }
            ClapWorkerCmd::LoadState { b64, reply } => {
                let res = (|| -> Result<()> {
                    let raw = base64::engine::general_purpose::STANDARD
                        .decode(b64.trim())
                        .map_err(|e| anyhow!("invalid base64 state: {e}"))?;
                    let handle = instance.plugin_handle();
                    let state_ext = handle
                        .get_extension::<PluginState>()
                        .ok_or_else(|| anyhow!("CLAP plugin does not expose PluginState"))?;
                    let mut cursor = Cursor::new(raw);
                    state_ext
                        .load(&handle, &mut cursor)
                        .map_err(|e| anyhow!("CLAP PluginState::load failed: {e}"))?;
                    Ok(())
                })();
                let _ = reply.send(res);
            }
            ClapWorkerCmd::GetParamValue { id, reply } => {
                if !pending_events.is_empty() {
                    if let Some(started) = started_opt.as_mut() {
                        output_events_buf.clear();
                        in_l[..1].fill(0.0);
                        in_r[..1].fill(0.0);
                        out_l[..1].fill(0.0);
                        out_r[..1].fill(0.0);
                        let input_events = InputEvents::from_buffer(&pending_events);
                        let mut output_events = OutputEvents::from_buffer(&mut output_events_buf);
                        let in_audio = in_ports.with_input_buffers([AudioPortBuffer {
                            latency: 0,
                            channels: AudioPortBufferType::f32_input_only([
                                InputChannel::constant(&mut in_l[..1]),
                                InputChannel::constant(&mut in_r[..1]),
                            ]),
                        }]);
                        let mut out_audio = out_ports.with_output_buffers([AudioPortBuffer {
                            latency: 0,
                            channels: AudioPortBufferType::f32_output_only([
                                &mut out_l[..1],
                                &mut out_r[..1],
                            ]),
                        }]);
                        let _ = started.process(
                            &in_audio,
                            &mut out_audio,
                            &input_events,
                            &mut output_events,
                            Some(steady_time),
                            None,
                        );
                        pending_events.clear();
                        steady_time = steady_time.saturating_add(1);
                    }
                }
                let handle = instance.plugin_handle();
                let val = handle
                    .get_extension::<PluginParams>()
                    .and_then(|ext| ext.get_value(&handle, id));
                let _ = reply.send(val);
            }
            ClapWorkerCmd::Reset => {
                pending_events.clear();
                steady_time = 0;
                if let Some(started) = started_opt.take() {
                    let stopped = started.stop_processing();
                    if let Ok(restarted) = stopped.start_processing() {
                        started_opt = Some(restarted);
                    } else {
                        // Cannot restart; keep deactivated cleanly
                    }
                }
            }
            ClapWorkerCmd::Shutdown => {
                break;
            }
        }
    }

    // Clean CLAP teardown: stop_processing -> deactivate -> drop instance
    if let Some(started) = started_opt.take() {
        let stopped = started.stop_processing();
        instance.deactivate(stopped);
    }
    drop(instance);
    drop(entry);
}
