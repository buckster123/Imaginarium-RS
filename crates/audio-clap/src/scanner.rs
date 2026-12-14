//! CLAP plugin filesystem discovery (`~/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap`, `CLAP_PATH`).

use std::path::{Path, PathBuf};

use clack_host::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClapPluginInfo {
    pub path: String,
    pub plugin_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClapScanReport {
    pub searched_dirs: Vec<String>,
    pub plugins: Vec<ClapPluginInfo>,
    #[serde(default)]
    pub errors: Vec<String>,
}

/// Standard OS CLAP plugin search directories (per CLAP spec).
pub fn default_clap_search_paths() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(custom) = std::env::var("CLAP_PATH") {
        let sep = if cfg!(windows) { ';' } else { ':' };
        for part in custom.split(sep).filter(|s| !s.trim().is_empty()) {
            dirs.push(PathBuf::from(part.trim()));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home).join(".clap");
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    for sys in ["/usr/lib/clap", "/usr/local/lib/clap"] {
        let p = PathBuf::from(sys);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

/// Scan default CLAP search paths (plus optional extra directories) for `.clap` bundles
/// and enumerate every plugin descriptor exposed by each bundle's `PluginFactory`.
pub fn scan_clap_plugins(extra_dirs: &[PathBuf]) -> ClapScanReport {
    let mut dirs = if extra_dirs.is_empty() {
        default_clap_search_paths()
    } else {
        extra_dirs.to_vec()
    };
    dirs.sort();
    dirs.dedup();

    let mut report = ClapScanReport {
        searched_dirs: dirs.iter().map(|d| d.display().to_string()).collect(),
        plugins: Vec::new(),
        errors: Vec::new(),
    };

    let mut clap_files = Vec::new();
    for dir in &dirs {
        if dir.is_dir() {
            collect_clap_files(dir, &mut clap_files);
        }
    }
    clap_files.sort();
    clap_files.dedup();

    for file in clap_files {
        match inspect_clap_file_descriptors(&file) {
            Ok(mut found) => report.plugins.append(&mut found),
            Err(e) => report.errors.push(format!("{}: {e}", file.display())),
        }
    }
    report
}

fn collect_clap_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_clap = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("clap"));
        if is_clap {
            out.push(path);
        } else if path.is_dir() {
            collect_clap_files(&path, out);
        }
    }
}

/// Enumerate descriptors from an already-loaded `PluginEntry` (used by both disk scanner
/// and in-process test plugins).
pub fn descriptors_from_entry(entry: &PluginEntry, source_path: &str) -> Vec<ClapPluginInfo> {
    let Some(factory) = entry.get_plugin_factory() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for desc in factory.plugin_descriptors() {
        let Some(id) = desc.id().and_then(|c| c.to_str().ok()) else {
            continue;
        };
        let name = desc
            .name()
            .and_then(|c| c.to_str().ok())
            .unwrap_or(id)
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
        let description = desc
            .description()
            .and_then(|c| c.to_str().ok())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let features = desc
            .features()
            .filter_map(|c| c.to_str().ok().map(str::to_string))
            .collect();
        out.push(ClapPluginInfo {
            path: source_path.to_string(),
            plugin_id: id.to_string(),
            name,
            vendor,
            version,
            description,
            features,
        });
    }
    out
}

/// Load a `.clap` shared library on disk and list all plugin descriptors inside it.
pub fn inspect_clap_file_descriptors(path: &Path) -> anyhow::Result<Vec<ClapPluginInfo>> {
    // SAFETY: Loading an external CLAP plugin shared library via clack-host's documented entry API.
    let entry = unsafe { PluginEntry::load(path) }
        .map_err(|e| anyhow::anyhow!("failed to load CLAP entry {}: {e}", path.display()))?;
    Ok(descriptors_from_entry(&entry, &path.display().to_string()))
}
