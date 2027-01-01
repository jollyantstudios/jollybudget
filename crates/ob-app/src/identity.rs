//! This installation's device identity, created on first write and reused after.
//!
//! Stored as JSON in the user's config folder (or `$OB_CONFIG_DIR`):
//! macOS `~/Library/Application Support/jolly-budget/device.json`,
//! Windows `%APPDATA%/jolly-budget/device.json`, elsewhere `$XDG_CONFIG_HOME/jolly-budget/device.json`
//! or `~/.config/jolly-budget/device.json`.

use anyhow::{Context, Result};
use ob_format::DeviceIdentity;
use serde_json::json;
use std::path::PathBuf;

/// The app's configuration folder (`OB_CONFIG_DIR`, or the platform's usual place).
pub fn config_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("OB_CONFIG_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if cfg!(target_os = "windows") {
        if let Some(base) = std::env::var_os("APPDATA") {
            return Ok(config_in(PathBuf::from(base)));
        }
    }
    if !cfg!(target_os = "macos") {
        if let Some(base) = std::env::var_os("XDG_CONFIG_HOME") {
            return Ok(config_in(PathBuf::from(base)));
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set; set OB_CONFIG_DIR")?;
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join(".config")
    };
    Ok(config_in(base))
}

fn config_in(base: PathBuf) -> PathBuf {
    let current = base.join("jolly-budget");
    let legacy = base.join("open-budget");
    // Existing installations keep their device identity and saved cloud settings.
    if !current.join("device.json").is_file() && legacy.is_dir() {
        legacy
    } else {
        current
    }
}

fn default_name() -> String {
    ["HOSTNAME", "COMPUTERNAME"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty()))
        .map(|h| format!("Jolly Budget on {h}"))
        .unwrap_or_else(|| "Jolly Budget".to_string())
}

/// Loads the identity, creating and saving a new one the first time.
pub fn load_or_create() -> Result<(DeviceIdentity, PathBuf, bool)> {
    let path = config_dir()?.join("device.json");
    if path.is_file() {
        let v: serde_json::Value = serde_json::from_slice(
            &std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?,
        )
        .with_context(|| format!("parsing {}", path.display()))?;
        let guid = v["deviceGUID"]
            .as_str()
            .context("device.json has no deviceGUID")?
            .to_string();
        let name = v["friendlyName"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(default_name);
        return Ok((
            DeviceIdentity {
                guid,
                friendly_name: name,
            },
            path,
            false,
        ));
    }
    let id = DeviceIdentity::generate(default_name());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let body = serde_json::to_vec_pretty(
        &json!({"deviceGUID": id.guid, "friendlyName": id.friendly_name}),
    )?;
    std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
    Ok((id, path, true))
}
