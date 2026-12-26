//! Imaginarium Audio Forge Phase 5 + Milestone 5 — Unified Pure-Rust `CLAP` + MIT `VST3`
//! Plugin Host, Crash-Isolated Subprocess Scanner/Worker, JSON Parameter Introspection,
//! State Save/Restore, and Deterministic Offline Block Hosting.

pub mod host;
pub mod scanner;
pub mod unified;
pub mod vst3_host;

use std::collections::BTreeMap;
use std::path::Path;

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
pub use unified::{
    build_external_plugin_fx, build_external_plugin_synth, filter_and_paginate_params,
    inspect_external_plugin, inspect_plugin_in_process, probe_bundle_in_process,
    run_sandboxed_worker_cmd, scan_external_plugins, validate_confined_plugin_path,
    ExternalInspectResult, ExternalParamInfo, ExternalPluginInfo, ExternalScanReport, PluginFormat,
};
pub use vst3_host::{
    default_vst3_search_paths, discover_vst3_bundles, hex_to_tuid, inspect_vst3_bundle_descriptors,
    inspect_vst3_plugin_params, resolve_vst3_binary, tuid_to_hex, Vst3InspectResult, Vst3ParamInfo,
    Vst3PluginHost, Vst3PluginInfo,
};

/// Build a `UniversalSynth` for either a `.clap` or `.vst3` plugin, resolving relative paths
/// against `project_dir` (preserves backwards-compatible name `build_clap_synth`).
pub fn build_clap_synth(
    project_dir: &Path,
    plugin_path: &str,
    plugin_id: &str,
    state_b64: Option<&str>,
    params: &BTreeMap<String, f64>,
) -> Result<Box<dyn UniversalSynth>> {
    build_external_plugin_synth(project_dir, plugin_path, plugin_id, state_b64, params)
}
