//! Milestone 5 Unified External Plugin Host (`CLAP` + MIT `VST3`) & Crash-Isolated Subprocess Sandbox.
//!
//! Provides:
//! - Unified `PluginFormat` (`Clap | Vst3`), `ExternalPluginInfo`, `ExternalParamInfo`,
//!   `ExternalScanReport`, and paginated/filterable `ExternalInspectResult` (`search: "cutoff|filter|reverb"`).
//! - Crash-isolated subprocess scanner & inspector: spawns `<worker_exe> internal-plugin-worker ...`
//!   with a strict wall-clock timeout so a segfaulting/aborting third-party `.clap` or `.vst3`
//!   can NEVER take down the DAW, Vue UI, HTTP server, or MCP server!

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use audio_core::{TrackFx, UniversalSynth};
use serde::{Deserialize, Serialize};

use crate::host::{inspect_clap_plugin_params, ClapSynthHost};
use crate::scanner::{default_clap_search_paths, inspect_clap_file_descriptors};
use crate::vst3_host::{
    discover_vst3_bundles, inspect_vst3_bundle_descriptors, inspect_vst3_plugin_params,
    Vst3PluginHost,
};

/// External audio plugin standard supported by Audio Forge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginFormat {
    Clap,
    Vst3,
}

impl PluginFormat {
    /// Classify a path that has already been validated, or fall back by extension.
    pub fn from_path(path: &Path) -> Self {
        Self::try_from_path(path).unwrap_or(Self::Clap)
    }

    /// Strict plugin bundle format check: accepts ONLY `.clap` or `.vst3` files/bundles
    /// (including inner binaries inside a `<Bundle>.vst3/` directory) and rejects bare `.so`/`.dll` files.
    pub fn try_from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("vst3") => return Ok(Self::Vst3),
            Some("clap") => return Ok(Self::Clap),
            _ => {}
        }
        for anc in path.ancestors().skip(1) {
            if anc
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("vst3"))
            {
                return Ok(Self::Vst3);
            }
        }
        Err(anyhow!(
            "unsupported external plugin path '{}' (only .clap and .vst3 bundles are permitted)",
            path.display()
        ))
    }
}

/// Canonicalize `plugin_path`, require a valid `.clap` or `.vst3` bundle extension, and enforce
/// containment inside standard OS plugin search directories (or explicit `extra_allowed_roots`).
pub fn validate_confined_plugin_path(
    plugin_path: &Path,
    extra_allowed_roots: &[PathBuf],
) -> Result<(PathBuf, PluginFormat)> {
    let fmt = PluginFormat::try_from_path(plugin_path)?;
    let canon = std::fs::canonicalize(plugin_path).with_context(|| {
        format!(
            "plugin bundle '{}' does not exist or is not accessible",
            plugin_path.display()
        )
    })?;
    let mut roots = crate::scanner::default_clap_search_paths();
    roots.extend(crate::vst3_host::default_vst3_search_paths());
    roots.extend_from_slice(extra_allowed_roots);

    let allowed = roots.iter().any(|root| {
        std::fs::canonicalize(root)
            .map(|cr| canon.starts_with(&cr))
            .unwrap_or(false)
    });
    if !allowed {
        return Err(anyhow!(
            "refusing to load external plugin '{}' outside approved CLAP/VST3 plugin directories",
            canon.display()
        ));
    }
    Ok((canon, fmt))
}

/// Unified descriptor for a discovered `.clap` or `.vst3` plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalPluginInfo {
    pub format: PluginFormat,
    pub path: String,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vendor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
}

/// Unified compact parameter entry returned by `imaginarium_forge_plugin_inspect`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalParamInfo {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub module: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub current: f64,
    #[serde(default)]
    pub is_read_only: bool,
}

/// Unified scan report across CLAP and VST3 search directories.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalScanReport {
    pub searched_dirs: Vec<String>,
    pub plugins: Vec<ExternalPluginInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    pub sandboxed: bool,
}

/// Compact, paginated & search-filtered parameter inspection result (27B-friendly token budget!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalInspectResult {
    pub format: PluginFormat,
    pub path: String,
    pub plugin_id: String,
    pub name: String,
    pub total_param_count: usize,
    pub matched_param_count: usize,
    pub offset: usize,
    pub limit: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    pub params: Vec<ExternalParamInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_b64: Option<String>,
}

/// Filter & paginate an `ExternalInspectResult`'s parameters using a pipe-separated case-insensitive
/// search expression (e.g. `"cutoff|filter|reverb"`).
pub fn filter_and_paginate_params(
    all_params: Vec<ExternalParamInfo>,
    search: Option<&str>,
    offset: usize,
    limit: usize,
) -> (usize, usize, Vec<ExternalParamInfo>) {
    let total = all_params.len();
    let terms: Vec<String> = search
        .map(|s| {
            s.split('|')
                .map(|t| t.trim().to_ascii_lowercase())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let filtered: Vec<ExternalParamInfo> = if terms.is_empty() {
        all_params
    } else {
        all_params
            .into_iter()
            .filter(|p| {
                let hay = format!("{} {} {}", p.id, p.name, p.module).to_ascii_lowercase();
                terms.iter().any(|t| hay.contains(t.as_str()))
            })
            .collect()
    };

    let matched = filtered.len();
    let eff_limit = limit.clamp(1, 250);
    let page = filtered.into_iter().skip(offset).take(eff_limit).collect();
    (total, matched, page)
}

/// Probe a single `.clap` or `.vst3` bundle in-process (invoked inside the sandbox worker subprocess).
pub fn probe_bundle_in_process(path: &Path) -> Result<Vec<ExternalPluginInfo>> {
    match PluginFormat::from_path(path) {
        PluginFormat::Clap => {
            let descs = inspect_clap_file_descriptors(path)?;
            Ok(descs
                .into_iter()
                .map(|d| ExternalPluginInfo {
                    format: PluginFormat::Clap,
                    path: d.path,
                    id: d.plugin_id,
                    name: d.name,
                    vendor: d.vendor.unwrap_or_default(),
                    version: d.version.unwrap_or_default(),
                    features: d.features,
                })
                .collect())
        }
        PluginFormat::Vst3 => {
            let descs = inspect_vst3_bundle_descriptors(path)?;
            Ok(descs
                .into_iter()
                .map(|d| ExternalPluginInfo {
                    format: PluginFormat::Vst3,
                    path: d.path,
                    id: d.id,
                    name: d.name,
                    vendor: d.vendor,
                    version: String::new(),
                    features: vec![d.category],
                })
                .collect())
        }
    }
}

/// Inspect a single `.clap` or `.vst3` plugin's parameters in-process (invoked inside sandbox worker).
pub fn inspect_plugin_in_process(
    path: &Path,
    plugin_id: &str,
    search: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<ExternalInspectResult> {
    let format = PluginFormat::from_path(path);
    match format {
        PluginFormat::Clap => {
            let res = inspect_clap_plugin_params(path, plugin_id)?;
            let all: Vec<ExternalParamInfo> = res
                .params
                .into_iter()
                .map(|p| ExternalParamInfo {
                    id: p.id.to_string(),
                    name: p.name,
                    module: p.module,
                    min: p.min_value,
                    max: p.max_value,
                    default: p.default_value,
                    current: p.current_value,
                    is_read_only: p.is_readonly,
                })
                .collect();
            let (total_param_count, matched_param_count, params) =
                filter_and_paginate_params(all, search, offset, limit);
            Ok(ExternalInspectResult {
                format,
                path: path.to_string_lossy().into_owned(),
                plugin_id: res.plugin_id,
                name: res.name,
                total_param_count,
                matched_param_count,
                offset,
                limit: limit.clamp(1, 250),
                search: search.map(str::to_string),
                params,
                state_b64: None,
            })
        }
        PluginFormat::Vst3 => {
            let res = inspect_vst3_plugin_params(path, plugin_id)?;
            let all: Vec<ExternalParamInfo> = res
                .params
                .into_iter()
                .map(|p| ExternalParamInfo {
                    id: p.id.to_string(),
                    name: p.name,
                    module: p.units,
                    min: 0.0,
                    max: 1.0,
                    default: p.default_value,
                    current: p.current_value,
                    is_read_only: p.is_read_only,
                })
                .collect();
            let (total_param_count, matched_param_count, params) =
                filter_and_paginate_params(all, search, offset, limit);
            Ok(ExternalInspectResult {
                format,
                path: path.to_string_lossy().into_owned(),
                plugin_id: res.plugin_id,
                name: res.name,
                total_param_count,
                matched_param_count,
                offset,
                limit: limit.clamp(1, 250),
                search: search.map(str::to_string),
                params,
                state_b64: res.state_b64,
            })
        }
    }
}

/// Run an arbitrary subprocess with a strict wall-clock timeout and capture stdout cleanly.
/// Drains `stdout` and `stderr` concurrently on background threads so large payloads
/// (e.g. >64 KB VST3 `state_b64` blobs from Vital / Surge XT) never deadlock on pipe capacity!
pub fn run_sandboxed_worker_cmd(exe: &Path, args: &[&str], timeout: Duration) -> Result<String> {
    const MAX_WORKER_PIPE_BYTES: u64 = 16 * 1024 * 1024;
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawn crash-isolated plugin worker '{}'", exe.display()))?;

    let out_handle = child.stdout.take().map(|out_pipe| {
        std::thread::spawn(move || -> Vec<u8> {
            let mut buf = Vec::new();
            let _ = out_pipe.take(MAX_WORKER_PIPE_BYTES).read_to_end(&mut buf);
            buf
        })
    });
    let err_handle = child.stderr.take().map(|err_pipe| {
        std::thread::spawn(move || -> Vec<u8> {
            let mut buf = Vec::new();
            let _ = err_pipe.take(MAX_WORKER_PIPE_BYTES).read_to_end(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
                let stderr_bytes = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();
                if status.success() {
                    return Ok(String::from_utf8_lossy(&stdout).into_owned());
                }
                let stderr = String::from_utf8_lossy(&stderr_bytes);
                #[cfg(unix)]
                {
                    use std::os::unix::process::ExitStatusExt;
                    if let Some(sig) = status.signal() {
                        return Err(anyhow!(
                            "sandboxed plugin worker crashed with signal {sig} (isolated safely): {}",
                            stderr.trim()
                        ));
                    }
                }
                return Err(anyhow!(
                    "sandboxed plugin worker exited with {} ({})",
                    status,
                    stderr.trim()
                ));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(h) = out_handle {
                        let _ = h.join();
                    }
                    if let Some(h) = err_handle {
                        let _ = h.join();
                    }
                    return Err(anyhow!(
                        "sandboxed plugin worker timed out after {:.1}s (killed safely)",
                        timeout.as_secs_f32()
                    ));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(anyhow!("wait on plugin worker: {e}"));
            }
        }
    }
}

fn collect_clap_bundles(extra_dirs: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirs = default_clap_search_paths();
    dirs.extend(extra_dirs.iter().cloned());
    dirs.sort();
    dirs.dedup();
    let mut bundles = Vec::new();
    for d in &dirs {
        if !d.is_dir() {
            continue;
        }
        collect_ext_recursive(d, "clap", 0, &mut bundles);
    }
    bundles.sort();
    bundles.dedup();
    (dirs, bundles)
}

fn collect_ext_recursive(dir: &Path, ext: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case(ext))
            .unwrap_or(false)
        {
            out.push(p);
        } else if p.is_dir() {
            collect_ext_recursive(&p, ext, depth + 1, out);
        }
    }
}

/// Scan installed `.clap` and `.vst3` plugins across OS directories + optional `extra_dirs`.
/// When `worker_exe` is `Some`, probes EVERY bundle inside an isolated child process so a
/// segfaulting third-party plugin can NEVER crash the host DAW or MCP server!
pub fn scan_external_plugins(
    extra_dirs: &[PathBuf],
    format_filter: Option<PluginFormat>,
    worker_exe: Option<&Path>,
) -> ExternalScanReport {
    let mut searched_dirs = Vec::new();
    let mut bundles = Vec::new();

    if format_filter.is_none() || format_filter == Some(PluginFormat::Clap) {
        let (dirs, found) = collect_clap_bundles(extra_dirs);
        searched_dirs.extend(dirs);
        bundles.extend(found);
    }
    if format_filter.is_none() || format_filter == Some(PluginFormat::Vst3) {
        let (dirs, found) = discover_vst3_bundles(extra_dirs);
        searched_dirs.extend(dirs);
        bundles.extend(found);
    }
    searched_dirs.sort();
    searched_dirs.dedup();

    let mut plugins = Vec::new();
    let mut errors = Vec::new();
    let sandboxed = worker_exe.is_some();

    for bundle in bundles {
        let res = if let Some(exe) = worker_exe {
            let p_str = bundle.to_string_lossy().into_owned();
            run_sandboxed_worker_cmd(
                exe,
                &["internal-plugin-worker", "probe", "--path", &p_str],
                Duration::from_secs(10),
            )
            .and_then(|json_out| {
                serde_json::from_str::<Vec<ExternalPluginInfo>>(json_out.trim())
                    .context("parse sandbox worker probe JSON")
            })
        } else {
            probe_bundle_in_process(&bundle)
        };

        match res {
            Ok(found) => plugins.extend(found),
            Err(e) => errors.push(format!("{}: {e}", bundle.display())),
        }
    }

    ExternalScanReport {
        searched_dirs: searched_dirs
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        plugins,
        errors,
        sandboxed,
    }
}

/// Inspect a `.clap` or `.vst3` plugin's parameters with pagination & search filter,
/// running inside the crash-isolated worker subprocess when available and enforcing
/// canonical plugin directory confinement.
pub fn inspect_external_plugin(
    path: &Path,
    plugin_id: &str,
    search: Option<&str>,
    offset: usize,
    limit: usize,
    worker_exe: Option<&Path>,
) -> Result<ExternalInspectResult> {
    let (canon_path, _) = validate_confined_plugin_path(path, &[])?;
    if let Some(exe) = worker_exe {
        let p_str = canon_path.to_string_lossy().into_owned();
        let off_str = offset.to_string();
        let lim_str = limit.clamp(1, 250).to_string();
        let mut args = vec![
            "internal-plugin-worker",
            "inspect",
            "--path",
            &p_str,
            "--plugin-id",
            plugin_id,
            "--offset",
            &off_str,
            "--limit",
            &lim_str,
        ];
        if let Some(q) = search.filter(|s| !s.trim().is_empty()) {
            args.push("--search");
            args.push(q);
        }
        let out = run_sandboxed_worker_cmd(exe, &args, Duration::from_secs(15))?;
        serde_json::from_str::<ExternalInspectResult>(out.trim())
            .context("parse sandbox worker inspect JSON")
    } else {
        inspect_plugin_in_process(&canon_path, plugin_id, search, offset, limit)
    }
}

/// Build a unified external plugin instrument (`UniversalSynth`) auto-dispatching `.clap` vs `.vst3`.
pub fn build_external_plugin_synth(
    project_dir: &Path,
    plugin_path: &str,
    plugin_id: &str,
    state_b64: Option<&str>,
    params: &BTreeMap<String, f64>,
) -> Result<Box<dyn UniversalSynth>> {
    let p = PathBuf::from(plugin_path);
    let candidate = if p.is_absolute() {
        p
    } else {
        project_dir.join(p)
    };
    let (full, fmt) = validate_confined_plugin_path(&candidate, &[])?;
    match fmt {
        PluginFormat::Vst3 => {
            let host = Vst3PluginHost::from_file(&full, plugin_id, state_b64, params)?;
            Ok(Box::new(host))
        }
        PluginFormat::Clap => {
            let host = ClapSynthHost::from_file(&full, plugin_id, state_b64, params)?;
            Ok(Box::new(host))
        }
    }
}

/// Build an external `.vst3` effect processor (`TrackFx`) from a bundle path + plugin ID.
pub fn build_external_plugin_fx(
    project_dir: &Path,
    plugin_path: &str,
    plugin_id: &str,
    state_b64: Option<&str>,
    params: &BTreeMap<String, f64>,
) -> Result<Box<dyn TrackFx>> {
    let p = PathBuf::from(plugin_path);
    let candidate = if p.is_absolute() {
        p
    } else {
        project_dir.join(p)
    };
    let (full, fmt) = validate_confined_plugin_path(&candidate, &[])?;
    match fmt {
        PluginFormat::Vst3 => {
            let host = Vst3PluginHost::from_file(&full, plugin_id, state_b64, params)?;
            Ok(Box::new(host))
        }
        PluginFormat::Clap => Err(anyhow!(
            "CLAP FX hosting uses instrument track routing; use SoundSource::ClapPlugin"
        )),
    }
}

#[cfg(test)]
mod confinement_tests {
    use super::*;

    #[test]
    fn rejects_non_plugin_extensions_and_unconfined_paths() {
        assert!(PluginFormat::try_from_path(Path::new("/tmp/evil.so")).is_err());
        assert!(PluginFormat::try_from_path(Path::new("/tmp/00.bin")).is_err());
        assert_eq!(
            PluginFormat::try_from_path(Path::new("/usr/lib/clap/surge.clap")).unwrap(),
            PluginFormat::Clap
        );
        assert_eq!(
            PluginFormat::try_from_path(Path::new("/usr/lib/vst3/Vital.vst3")).unwrap(),
            PluginFormat::Vst3
        );

        let tmp = tempfile::tempdir().unwrap();
        let rogue = tmp.path().join("rogue.clap");
        std::fs::write(&rogue, b"not-an-elf").unwrap();
        let err = validate_confined_plugin_path(&rogue, &[])
            .expect_err("plugin outside system dirs must be rejected");
        assert!(err.to_string().contains("outside approved"));

        // Explicitly allowlisted root succeeds
        let (ok_path, fmt) =
            validate_confined_plugin_path(&rogue, &[tmp.path().to_path_buf()]).unwrap();
        assert_eq!(fmt, PluginFormat::Clap);
        assert!(ok_path.ends_with("rogue.clap"));
    }
}
