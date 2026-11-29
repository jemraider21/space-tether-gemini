use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::paths;

/// Extracted COSMIC desktop theme palette mapped to agent TUI color tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CosmicAccentPalette {
    pub is_dark: bool,
    pub accent_hex: String,
    pub background_hex: String,
    pub surface_hex: String,
    pub text_hex: String,
    pub muted_hex: String,
    pub accent_rgb: [u8; 3],
}

impl Default for CosmicAccentPalette {
    fn default() -> Self {
        Self {
            is_dark: true,
            accent_hex: "#00B8B8".to_string(),
            background_hex: "#1B1B1E".to_string(),
            surface_hex: "#26262B".to_string(),
            text_hex: "#F2F2F5".to_string(),
            muted_hex: "#9898A6".to_string(),
            accent_rgb: [0x00, 0xB8, 0xB8],
        }
    }
}

#[derive(Debug, Deserialize)]
struct CosmicRgb {
    red: f32,
    green: f32,
    blue: f32,
}

/// Reads the live COSMIC theme mode (`Dark` / `Light`) and accent color from `~/.config/cosmic/`
/// and builds a synchronized TUI palette.
pub fn read_cosmic_palette() -> CosmicAccentPalette {
    let is_dark = paths::cosmic_theme_mode_dir()
        .ok()
        .and_then(|dir| fs::read_to_string(dir.join("is_dark")).ok())
        .and_then(|raw| ron::from_str::<bool>(raw.trim()).ok())
        .unwrap_or(true);

    let accent_rgb = paths::cosmic_theme_dir(is_dark)
        .ok()
        .and_then(|dir| read_accent_rgb_from_dir(&dir))
        .unwrap_or([0x00, 0xB8, 0xB8]);

    build_palette_from_rgb(is_dark, accent_rgb)
}

pub fn read_accent_rgb_from_dir(theme_dir: &Path) -> Option<[u8; 3]> {
    for key in ["accent", "accent_color", "palette"] {
        let path = theme_dir.join(key);
        if let Ok(raw) = fs::read_to_string(&path)
            && let Some(rgb) = parse_cosmic_color_ron(&raw)
        {
            return Some(rgb);
        }
    }
    None
}

/// Parses COSMIC RON color representations (e.g. `(red: 0.38, green: 0.85, blue: 0.83, alpha: 1.0)`
/// or nested `accent_blue: Some((red: ..., green: ..., blue: ...))`).
pub fn parse_cosmic_color_ron(raw: &str) -> Option<[u8; 3]> {
    if let Ok(rgb) = ron::from_str::<CosmicRgb>(raw) {
        return Some(float_rgb_to_u8(rgb.red, rgb.green, rgb.blue));
    }
    // Try extracting `red:`, `green:`, `blue:` floats from nested RON structs (like CosmicTheme palette).
    let r = extract_ron_float(raw, "red:")?;
    let g = extract_ron_float(raw, "green:")?;
    let b = extract_ron_float(raw, "blue:")?;
    Some(float_rgb_to_u8(r, g, b))
}

fn extract_ron_float(raw: &str, key: &str) -> Option<f32> {
    let idx = raw.find(key)?;
    let rest = raw[idx + key.len()..].trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == 'E')
        .collect();
    token.parse::<f32>().ok()
}

fn float_rgb_to_u8(r: f32, g: f32, b: f32) -> [u8; 3] {
    let to_byte = |v: f32| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
    [to_byte(r), to_byte(g), to_byte(b)]
}

pub fn build_palette_from_rgb(is_dark: bool, accent_rgb: [u8; 3]) -> CosmicAccentPalette {
    let accent_hex = format!(
        "#{:02X}{:02X}{:02X}",
        accent_rgb[0], accent_rgb[1], accent_rgb[2]
    );
    if is_dark {
        CosmicAccentPalette {
            is_dark: true,
            accent_hex,
            background_hex: "#1B1B1E".to_string(),
            surface_hex: "#26262B".to_string(),
            text_hex: "#F2F2F5".to_string(),
            muted_hex: "#9898A6".to_string(),
            accent_rgb,
        }
    } else {
        CosmicAccentPalette {
            is_dark: false,
            accent_hex,
            background_hex: "#F5F5F7".to_string(),
            surface_hex: "#FFFFFF".to_string(),
            text_hex: "#1E1E22".to_string(),
            muted_hex: "#666673".to_string(),
            accent_rgb,
        }
    }
}

/// Regenerates TUI theme files from the active COSMIC accent color so supported agent TUIs
/// (OpenCode, Claude Code terminal palette, and generic Space Tether theme JSON) stay in sync.
pub fn sync_cosmic_theme_to_tuis() -> Result<(CosmicAccentPalette, Vec<PathBuf>)> {
    let palette = read_cosmic_palette();
    let out_dir = paths::tui_theme_output_dir()?;
    let written = write_tui_theme_files(&out_dir, &palette)?;
    Ok((palette, written))
}

pub fn write_tui_theme_files(
    out_dir: &Path,
    palette: &CosmicAccentPalette,
) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(out_dir)
        .with_context(|| format!("failed to create theme output dir {}", out_dir.display()))?;

    let mut written = Vec::new();

    // 1. Canonical Space Tether palette JSON
    let palette_path = out_dir.join("active-palette.json");
    fs::write(
        &palette_path,
        format!("{}\n", serde_json::to_string_pretty(palette)?),
    )?;
    written.push(palette_path);

    // 2. OpenCode theme JSON
    let opencode_theme = serde_json::json!({
        "$schema": "https://opencode.ai/theme.json",
        "defs": {
            "cosmicAccent": palette.accent_hex,
            "cosmicBg": palette.background_hex,
            "cosmicSurface": palette.surface_hex,
            "cosmicText": palette.text_hex,
            "cosmicMuted": palette.muted_hex
        },
        "theme": {
            "primary": { "dark": "cosmicAccent", "light": "cosmicAccent" },
            "background": { "dark": "cosmicBg", "light": "cosmicBg" },
            "backgroundPanel": { "dark": "cosmicSurface", "light": "cosmicSurface" },
            "text": { "dark": "cosmicText", "light": "cosmicText" },
            "textMuted": { "dark": "cosmicMuted", "light": "cosmicMuted" },
            "borderActive": { "dark": "cosmicAccent", "light": "cosmicAccent" }
        }
    });
    let opencode_path = out_dir.join("opencode-cosmic.json");
    fs::write(
        &opencode_path,
        format!("{}\n", serde_json::to_string_pretty(&opencode_theme)?),
    )?;
    written.push(opencode_path);

    // 3. Claude Code / terminal environment snippet
    let claude_env_path = out_dir.join("claude-cosmic.env");
    let mode_str = if palette.is_dark { "dark" } else { "light" };
    fs::write(
        &claude_env_path,
        format!(
            "# Generated by Space Tether COSMIC-to-TUI Theme Sync\n\
             SPACE_TETHER_THEME_MODE={mode_str}\n\
             SPACE_TETHER_ACCENT_HEX={}\n\
             SPACE_TETHER_BG_HEX={}\n",
            palette.accent_hex, palette.background_hex
        ),
    )?;
    written.push(claude_env_path);

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_cosmic_srgba_and_generates_tui_themes() {
        let raw = "(red: 0.0, green: 0.72156864, blue: 0.72156864, alpha: 1.0)";
        let rgb = parse_cosmic_color_ron(raw).expect("parse rgb");
        assert_eq!(rgb, [0, 184, 184]);

        let palette = build_palette_from_rgb(true, rgb);
        assert_eq!(palette.accent_hex, "#00B8B8");

        let tmp = TempDir::new().unwrap();
        let files = write_tui_theme_files(tmp.path(), &palette).expect("write themes");
        assert_eq!(files.len(), 3);
        assert!(tmp.path().join("opencode-cosmic.json").is_file());
    }
}
