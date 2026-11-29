use serde::{Deserialize, Serialize};
use std::env;
use std::path::{Path, PathBuf};

use crate::config::TerminalProfile;
use crate::paths;

/// Category of tool tracked by Space Tether's Declarative Tool Registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolCategory {
    AgentCli,
    LocalInference,
    TerminalEmulator,
}

/// How Space Tether can install a missing tool per environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallMethod {
    Mise { package: String },
    Flatpak { app_id: String },
    WebAppFallback { url: String },
    SystemPackage { hint: String },
}

/// Declarative definition for an external CLI, local server, or terminal emulator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub id: String,
    pub display_name: String,
    pub binary: String,
    pub category: ToolCategory,
    pub flatpak_id: Option<String>,
    pub desktop_file: Option<String>,
    pub install_method: InstallMethod,
    pub terminal_exec_args: Option<Vec<String>>,
}

/// Runtime detection status for a `ToolDescriptor`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDetection {
    pub descriptor: ToolDescriptor,
    pub installed: bool,
    pub resolved_path: Option<PathBuf>,
    pub detected_via: Option<String>,
}

/// Returns the built-in declarative tool registry covering agent CLIs, local servers, and terminals.
pub fn builtin_tool_registry() -> Vec<ToolDescriptor> {
    vec![
        // Coding Agent CLIs
        ToolDescriptor {
            id: "claude".to_string(),
            display_name: "Claude Code".to_string(),
            binary: "claude".to_string(),
            category: ToolCategory::AgentCli,
            flatpak_id: None,
            desktop_file: None,
            install_method: InstallMethod::Mise {
                package: "npm:@anthropic-ai/claude-code".to_string(),
            },
            terminal_exec_args: None,
        },
        ToolDescriptor {
            id: "codex".to_string(),
            display_name: "OpenAI Codex".to_string(),
            binary: "codex".to_string(),
            category: ToolCategory::AgentCli,
            flatpak_id: None,
            desktop_file: None,
            install_method: InstallMethod::Mise {
                package: "npm:@openai/codex".to_string(),
            },
            terminal_exec_args: None,
        },
        ToolDescriptor {
            id: "gemini".to_string(),
            display_name: "Gemini CLI".to_string(),
            binary: "gemini".to_string(),
            category: ToolCategory::AgentCli,
            flatpak_id: None,
            desktop_file: None,
            install_method: InstallMethod::Mise {
                package: "npm:@google/gemini-cli".to_string(),
            },
            terminal_exec_args: None,
        },
        ToolDescriptor {
            id: "opencode".to_string(),
            display_name: "OpenCode".to_string(),
            binary: "opencode".to_string(),
            category: ToolCategory::AgentCli,
            flatpak_id: None,
            desktop_file: None,
            install_method: InstallMethod::Mise {
                package: "github:anomalyco/opencode".to_string(),
            },
            terminal_exec_args: None,
        },
        // Local Inference Servers
        ToolDescriptor {
            id: "ollama".to_string(),
            display_name: "Ollama".to_string(),
            binary: "ollama".to_string(),
            category: ToolCategory::LocalInference,
            flatpak_id: None,
            desktop_file: None,
            install_method: InstallMethod::SystemPackage {
                hint: "curl -fsSL https://ollama.com/install.sh | sh".to_string(),
            },
            terminal_exec_args: None,
        },
        ToolDescriptor {
            id: "lmstudio".to_string(),
            display_name: "LM Studio".to_string(),
            binary: "lms".to_string(),
            category: ToolCategory::LocalInference,
            flatpak_id: None,
            desktop_file: Some("lm-studio.desktop".to_string()),
            install_method: InstallMethod::WebAppFallback {
                url: "https://lmstudio.ai/download".to_string(),
            },
            terminal_exec_args: None,
        },
        // Supported Terminal Emulators (Section 6.1)
        ToolDescriptor {
            id: "cosmic-term".to_string(),
            display_name: "COSMIC Terminal".to_string(),
            binary: "cosmic-term".to_string(),
            category: ToolCategory::TerminalEmulator,
            flatpak_id: Some("com.system76.CosmicTerm".to_string()),
            desktop_file: Some("com.system76.CosmicTerm.desktop".to_string()),
            install_method: InstallMethod::Flatpak {
                app_id: "com.system76.CosmicTerm".to_string(),
            },
            terminal_exec_args: Some(vec!["-e".to_string()]),
        },
        ToolDescriptor {
            id: "ghostty".to_string(),
            display_name: "Ghostty".to_string(),
            binary: "ghostty".to_string(),
            category: ToolCategory::TerminalEmulator,
            flatpak_id: None,
            desktop_file: Some("com.mitchellh.ghostty.desktop".to_string()),
            install_method: InstallMethod::SystemPackage {
                hint: "Install ghostty via your distro package manager".to_string(),
            },
            terminal_exec_args: Some(vec!["-e".to_string()]),
        },
        ToolDescriptor {
            id: "alacritty".to_string(),
            display_name: "Alacritty".to_string(),
            binary: "alacritty".to_string(),
            category: ToolCategory::TerminalEmulator,
            flatpak_id: None,
            desktop_file: Some("Alacritty.desktop".to_string()),
            install_method: InstallMethod::SystemPackage {
                hint: "Install alacritty via your distro package manager".to_string(),
            },
            terminal_exec_args: Some(vec!["-e".to_string()]),
        },
        ToolDescriptor {
            id: "kitty".to_string(),
            display_name: "Kitty".to_string(),
            binary: "kitty".to_string(),
            category: ToolCategory::TerminalEmulator,
            flatpak_id: None,
            desktop_file: Some("kitty.desktop".to_string()),
            install_method: InstallMethod::SystemPackage {
                hint: "Install kitty via your distro package manager".to_string(),
            },
            terminal_exec_args: Some(vec!["--".to_string()]),
        },
        ToolDescriptor {
            id: "wezterm".to_string(),
            display_name: "WezTerm".to_string(),
            binary: "wezterm".to_string(),
            category: ToolCategory::TerminalEmulator,
            flatpak_id: Some("org.wezfurlong.wezterm".to_string()),
            desktop_file: Some("org.wezfurlong.wezterm.desktop".to_string()),
            install_method: InstallMethod::Flatpak {
                app_id: "org.wezfurlong.wezterm".to_string(),
            },
            terminal_exec_args: Some(vec!["start".to_string(), "--".to_string()]),
        },
        ToolDescriptor {
            id: "foot".to_string(),
            display_name: "Foot".to_string(),
            binary: "foot".to_string(),
            category: ToolCategory::TerminalEmulator,
            flatpak_id: None,
            desktop_file: Some("foot.desktop".to_string()),
            install_method: InstallMethod::SystemPackage {
                hint: "Install foot via your distro package manager".to_string(),
            },
            terminal_exec_args: Some(vec!["--".to_string()]),
        },
    ]
}

/// Checks `$PATH`, `mise` shims (`~/.local/share/mise/shims`), and Flatpak/`.desktop` exports
/// for every tool in the registry.
pub fn detect_all_tools() -> Vec<ToolDetection> {
    let path_dirs: Vec<PathBuf> = env::var_os("PATH")
        .map(|p| env::split_paths(&p).collect())
        .unwrap_or_default();

    let mise_shims = paths::home_dir()
        .ok()
        .map(|h| h.join(".local/share/mise/shims"));

    let desktop_dirs = collect_desktop_dirs();

    builtin_tool_registry()
        .into_iter()
        .map(|desc| detect_tool(desc, &path_dirs, mise_shims.as_deref(), &desktop_dirs))
        .collect()
}

/// Auto-detects installed terminal emulators and returns their ready-to-use `TerminalProfile`s.
pub fn detect_installed_terminals() -> Vec<TerminalProfile> {
    detect_all_tools()
        .into_iter()
        .filter(|d| d.installed && d.descriptor.category == ToolCategory::TerminalEmulator)
        .map(|d| TerminalProfile {
            binary: d.descriptor.binary,
            exec_args: d
                .descriptor
                .terminal_exec_args
                .unwrap_or_else(|| vec!["-e".to_string()]),
        })
        .collect()
}

fn collect_desktop_dirs() -> Vec<PathBuf> {
    let mut dirs_list = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    if let Ok(home) = paths::home_dir() {
        dirs_list.push(home.join(".local/share/applications"));
        dirs_list.push(home.join(".local/share/flatpak/exports/share/applications"));
    }
    dirs_list
}

fn detect_tool(
    descriptor: ToolDescriptor,
    path_dirs: &[PathBuf],
    mise_shims: Option<&Path>,
    desktop_dirs: &[PathBuf],
) -> ToolDetection {
    if let Some(found) = find_executable(&descriptor.binary, path_dirs) {
        return ToolDetection {
            descriptor,
            installed: true,
            resolved_path: Some(found),
            detected_via: Some("PATH".to_string()),
        };
    }

    if let Some(shims) = mise_shims {
        let candidate = shims.join(&descriptor.binary);
        if is_executable_file(&candidate) {
            return ToolDetection {
                descriptor,
                installed: true,
                resolved_path: Some(candidate),
                detected_via: Some("mise".to_string()),
            };
        }
    }

    if let Some(desktop) = &descriptor.desktop_file {
        for dir in desktop_dirs {
            let candidate = dir.join(desktop);
            if candidate.is_file() {
                return ToolDetection {
                    descriptor,
                    installed: true,
                    resolved_path: Some(candidate),
                    detected_via: Some("desktop_entry".to_string()),
                };
            }
        }
    }

    if let Some(flatpak_id) = &descriptor.flatpak_id {
        for dir in desktop_dirs {
            let candidate = dir.join(format!("{flatpak_id}.desktop"));
            if candidate.is_file() {
                return ToolDetection {
                    descriptor,
                    installed: true,
                    resolved_path: Some(candidate),
                    detected_via: Some("flatpak".to_string()),
                };
            }
        }
    }

    ToolDetection {
        descriptor,
        installed: false,
        resolved_path: None,
        detected_via: None,
    }
}

fn find_executable(binary: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;

    #[test]
    fn detects_mise_shim_when_not_in_path() {
        let tmp = TempDir::new().unwrap();
        let shim = tmp.path().join("claude");
        fs::write(&shim, "#!/bin/sh\n").unwrap();
        let mut perms = fs::metadata(&shim).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&shim, perms).unwrap();

        let desc = builtin_tool_registry()
            .into_iter()
            .find(|t| t.id == "claude")
            .unwrap();

        let res = detect_tool(desc, &[], Some(tmp.path()), &[]);
        assert!(res.installed);
        assert_eq!(res.detected_via.as_deref(), Some("mise"));
        assert_eq!(res.resolved_path.as_deref(), Some(shim.as_path()));
    }
}
