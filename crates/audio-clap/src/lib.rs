//! Imaginarium Audio Forge Phase 5 — Pure-Rust CLAP Plugin Scanner, JSON Parameter
//! Introspection, State Save/Restore, and Deterministic Offline Block Host (`clack-host`).

pub mod host;
pub mod scanner;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use audio_core::UniversalSynth;

pub use host::{
    inspect_clap_plugin_params, inspect_entry_params, ClapInspectResult, ClapParamInfo,
    ClapSynthHost,
};
pub use scanner::{
    default_clap_search_paths, descriptors_from_entry, inspect_clap_file_descriptors,
    scan_clap_plugins, ClapPluginInfo, ClapScanReport,
};

/// Build a `ClapSynthHost` from a track's CLAP configuration, resolving relative `.clap`
/// paths against `project_dir`.
pub fn build_clap_synth(
    project_dir: &Path,
    plugin_path: &str,
    plugin_id: &str,
    state_b64: Option<&str>,
    params: &BTreeMap<String, f64>,
) -> Result<Box<dyn UniversalSynth>> {
    let p = PathBuf::from(plugin_path);
    let full = if p.is_absolute() {
        p
    } else {
        project_dir.join(p)
    };
    let host = ClapSynthHost::from_file(&full, plugin_id, state_b64, params)?;
    Ok(Box::new(host))
}
