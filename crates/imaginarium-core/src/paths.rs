//! Filesystem layout under `IMAGINARIUM_HOME` / platform XDG data & config dirs.
//!
//! Pure-Rust resolution (zero external `directories`/`option-ext` MPL-2.0 crates),
//! preserving 1:1 path compatibility with `directories::ProjectDirs::from("", "Imaginarium", "imaginarium")`.

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

const APPLICATION: &str = "imaginarium";
#[cfg(any(target_os = "macos", windows))]
const ORGANIZATION: &str = "Imaginarium";

fn non_empty_abs_path(var: &str) -> Option<PathBuf> {
    let val = std::env::var_os(var)?;
    if val.is_empty() {
        return None;
    }
    let p = PathBuf::from(val);
    if p.is_absolute() {
        Some(p)
    } else {
        None
    }
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
}

fn default_project_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return Some(
            user_home_dir()?
                .join("Library")
                .join("Application Support")
                .join(format!("{ORGANIZATION}.{APPLICATION}")),
        );
    }
    #[cfg(windows)]
    {
        let appdata = non_empty_abs_path("APPDATA")
            .or_else(|| Some(user_home_dir()?.join("AppData").join("Roaming")))?;
        return Some(appdata.join(ORGANIZATION).join(APPLICATION).join("data"));
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        let base = non_empty_abs_path("XDG_DATA_HOME")
            .or_else(|| Some(user_home_dir()?.join(".local").join("share")))?;
        Some(base.join(APPLICATION))
    }
}

fn default_project_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return Some(
            user_home_dir()?
                .join("Library")
                .join("Application Support")
                .join(format!("{ORGANIZATION}.{APPLICATION}")),
        );
    }
    #[cfg(windows)]
    {
        let appdata = non_empty_abs_path("APPDATA")
            .or_else(|| Some(user_home_dir()?.join("AppData").join("Roaming")))?;
        return Some(appdata.join(ORGANIZATION).join(APPLICATION).join("config"));
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        let base = non_empty_abs_path("XDG_CONFIG_HOME")
            .or_else(|| Some(user_home_dir()?.join(".config")))?;
        Some(base.join(APPLICATION))
    }
}

/// Resolve data home: `$IMAGINARIUM_HOME` or platform project data dir.
pub fn data_home() -> Result<PathBuf> {
    if let Ok(v) = std::env::var("IMAGINARIUM_HOME") {
        let p = PathBuf::from(v);
        if !p.as_os_str().is_empty() {
            return Ok(p);
        }
    }
    default_project_data_dir().ok_or_else(|| Error::config("could not resolve data directory"))
}

/// Config path: `$IMAGINARIUM_CONFIG` or `$IMAGINARIUM_HOME/config.toml` or XDG config.
pub fn config_path() -> Result<PathBuf> {
    if let Ok(v) = std::env::var("IMAGINARIUM_CONFIG") {
        if !v.is_empty() {
            return Ok(PathBuf::from(v));
        }
    }
    if let Ok(home) = std::env::var("IMAGINARIUM_HOME") {
        if !home.is_empty() {
            return Ok(PathBuf::from(home).join("config.toml"));
        }
    }
    let dir = default_project_config_dir()
        .ok_or_else(|| Error::config("could not resolve config directory"))?;
    Ok(dir.join("config.toml"))
}

pub fn ensure_layout(home: &Path) -> Result<()> {
    for sub in ["library", "cache", "tokens", "loras", "video-forge"] {
        std::fs::create_dir_all(home.join(sub))?;
    }
    Ok(())
}

pub fn db_path(home: &Path) -> PathBuf {
    home.join("imaginarium.db")
}

pub fn tokens_db_path(home: &Path) -> PathBuf {
    // Co-locate with main DB for simplicity; separate file also fine.
    home.join("tokens.db")
}

pub fn library_root(home: &Path) -> PathBuf {
    home.join("library")
}

pub fn cache_root(home: &Path) -> PathBuf {
    home.join("cache")
}

/// Confined directory for surgical & composed H3 `.safetensors` LoRA artifacts (`D6`).
pub fn loras_root(home: &Path) -> PathBuf {
    home.join("loras")
}

/// Confined project directory for Video-Forge multi-clip chains & reroll manifests.
pub fn video_forge_root(home: &Path) -> PathBuf {
    home.join("video-forge")
}

/// Job asset directory: `library/YYYY/MM/DD/<job_id>/`
pub fn job_dir(home: &Path, job_id: &str, when: chrono::DateTime<chrono::Utc>) -> PathBuf {
    library_root(home)
        .join(when.format("%Y").to_string())
        .join(when.format("%m").to_string())
        .join(when.format("%d").to_string())
        .join(job_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_dirs_resolve_to_imaginarium_leaf() {
        let data = default_project_data_dir().expect("data dir");
        let cfg = default_project_config_dir().expect("config dir");
        let data_s = data.to_string_lossy();
        let cfg_s = cfg.to_string_lossy();
        assert!(
            data_s.contains("imaginarium"),
            "unexpected data dir: {data_s}"
        );
        assert!(
            cfg_s.contains("imaginarium"),
            "unexpected config dir: {cfg_s}"
        );
    }
}
