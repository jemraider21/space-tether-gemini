use anyhow::{Context, Result};
use std::path::PathBuf;

use crate::{APP_ID, CONFIG_VERSION};

/// Returns the user's home directory.
pub fn home_dir() -> Result<PathBuf> {
    dirs::home_dir().context("unable to determine user home directory")
}

/// Returns the COSMIC RON configuration directory:
/// `~/.config/cosmic/io.github.jemraider21.SpaceTether/v1/` (respecting `XDG_CONFIG_HOME`).
pub fn cosmic_config_dir() -> Result<PathBuf> {
    let base = dirs::config_dir().context("unable to determine XDG config directory")?;
    Ok(base
        .join("cosmic")
        .join(APP_ID)
        .join(format!("v{CONFIG_VERSION}")))
}

/// Returns the Space Tether cache directory (`$XDG_CACHE_HOME/space-tether/`).
pub fn cache_dir() -> Result<PathBuf> {
    let base = dirs::cache_dir().context("unable to determine XDG cache directory")?;
    Ok(base.join("space-tether"))
}

/// Returns the atomic usage snapshot cache file (`$XDG_CACHE_HOME/space-tether/usage.json`).
pub fn usage_cache_file() -> Result<PathBuf> {
    Ok(cache_dir()?.join("usage.json"))
}

/// Returns the cached discovered cloud/local models file (`$XDG_CACHE_HOME/space-tether/models.json`).
pub fn models_cache_file() -> Result<PathBuf> {
    Ok(cache_dir()?.join("models.json"))
}

/// Returns the persisted crash history file (`$XDG_CACHE_HOME/space-tether/crashes.json`).
pub fn crashes_history_file() -> Result<PathBuf> {
    Ok(cache_dir()?.join("crashes.json"))
}

/// Returns the live agent sessions snapshot file (`$XDG_CACHE_HOME/space-tether/sessions.json`).
pub fn sessions_state_file() -> Result<PathBuf> {
    Ok(cache_dir()?.join("sessions.json"))
}

/// Returns the COSMIC theme directory for Dark or Light mode.
pub fn cosmic_theme_dir(dark: bool) -> Result<PathBuf> {
    let base = dirs::config_dir().context("unable to determine XDG config directory")?;
    let name = if dark {
        "com.system76.CosmicTheme.Dark"
    } else {
        "com.system76.CosmicTheme.Light"
    };
    Ok(base.join("cosmic").join(name).join("v1"))
}

/// Returns the COSMIC theme mode directory (`~/.config/cosmic/com.system76.CosmicTheme.Mode/v1/`).
pub fn cosmic_theme_mode_dir() -> Result<PathBuf> {
    let base = dirs::config_dir().context("unable to determine XDG config directory")?;
    Ok(base
        .join("cosmic")
        .join("com.system76.CosmicTheme.Mode")
        .join("v1"))
}

/// Returns the output directory for generated TUI color palettes (`$XDG_CONFIG_HOME/space-tether/themes/`).
pub fn tui_theme_output_dir() -> Result<PathBuf> {
    let base = dirs::config_dir().context("unable to determine XDG config directory")?;
    Ok(base.join("space-tether").join("themes"))
}

/// Returns the default Git-based multi-machine sync directory (`~/.local/share/space-tether/sync/`).
pub fn default_sync_dir() -> Result<PathBuf> {
    let base = dirs::data_local_dir().context("unable to determine XDG data directory")?;
    Ok(base.join("space-tether").join("sync"))
}

/// Returns the default fallback working directory (`~/Work`) used when launching from `$HOME`.
pub fn default_fallback_workdir() -> Result<PathBuf> {
    Ok(home_dir()?.join("Work"))
}

/// Returns the Unix domain socket path for `space-tether-watch` (`$XDG_RUNTIME_DIR/space-tether-watch.sock`).
pub fn watch_socket_path() -> Result<PathBuf> {
    if let Some(runtime_dir) = dirs::runtime_dir() {
        return Ok(runtime_dir.join("space-tether-watch.sock"));
    }
    if let Ok(env_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !env_dir.is_empty()
    {
        return Ok(PathBuf::from(env_dir).join("space-tether-watch.sock"));
    }
    Ok(std::env::temp_dir().join("space-tether-watch.sock"))
}

/// Returns a filesystem-safe hostname identifier for per-machine sync files (`usage/<hostname>.json`).
pub fn hostname_slug() -> String {
    let raw = std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "localhost".to_string());

    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();

    if sanitized.is_empty() {
        "localhost".to_string()
    } else {
        sanitized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosmic_config_dir_ends_with_app_id_and_version() {
        let dir = cosmic_config_dir().expect("config dir");
        assert!(dir.ends_with(format!("cosmic/{APP_ID}/v{CONFIG_VERSION}")));
    }

    #[test]
    fn hostname_slug_is_non_empty_and_safe() {
        let slug = hostname_slug();
        assert!(!slug.is_empty());
        assert!(
            slug.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
    }
}
