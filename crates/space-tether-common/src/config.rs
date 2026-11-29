use anyhow::{Context, Result};
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

use crate::paths;

/// Supported AI provider protocol adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderAdapterKind {
    OpenAiCompatible,
    AnthropicCompatible,
    GoogleGemini,
}

/// How Space Tether authenticates against a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthMode {
    /// Delegate authentication and execution to an installed CLI (`claude`, `codex`, `gemini`, `opencode`).
    CliDelegated,
    /// Load API key or OAuth token from Linux Secret Service via `oo7`.
    SecretService,
    /// No authentication required (e.g., local Ollama / LM Studio instance).
    None,
}

/// Provider or agent backend profile stored in non-secret RON configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: String,
    pub display_name: String,
    pub adapter: ProviderAdapterKind,
    pub base_url: String,
    pub default_model: Option<String>,
    pub cli_binary: Option<String>,
    pub auth_mode: AuthMode,
    pub enabled: bool,
}

/// Preferred interactive launch mode for agent sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum InteractionMode {
    BuiltInChat,
    #[default]
    TerminalTui,
}

/// Terminal emulator execution profile stored in RON config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalProfile {
    pub binary: String,
    pub exec_args: Vec<String>,
}

impl Default for TerminalProfile {
    fn default() -> Self {
        Self {
            binary: "cosmic-term".to_string(),
            exec_args: vec!["-e".to_string()],
        }
    }
}

impl TerminalProfile {
    /// Builds the full argument vector to execute a command inside this terminal emulator.
    pub fn build_command_args(&self, command: &[String]) -> Vec<String> {
        let mut args = self.exec_args.clone();
        args.extend(command.iter().cloned());
        args
    }
}

/// Structured auto-approval guardrail level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ApprovalPolicy {
    #[default]
    AskEveryTime,
    AllowlistedWorkspacesOnly,
    AutoApproveAll,
}

/// Independent safeguards for system-triggered (non-interactive) agent sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomatedTriggerSafeguards {
    /// Crash diagnosis triggered by `systemd-coredump` defaults to `AskEveryTime` (read-only/ask-first)
    /// even when interactive auto-approve is enabled.
    pub coredump_diagnosis: ApprovalPolicy,
    /// Background maintenance or skill triggers.
    pub background_tasks: ApprovalPolicy,
}

impl Default for AutomatedTriggerSafeguards {
    fn default() -> Self {
        Self {
            coredump_diagnosis: ApprovalPolicy::AskEveryTime,
            background_tasks: ApprovalPolicy::AskEveryTime,
        }
    }
}

/// Structured auto-approve guardrail configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GuardrailPolicy {
    pub default_policy: ApprovalPolicy,
    pub allowlisted_workspaces: Vec<PathBuf>,
    pub per_agent_overrides: BTreeMap<String, ApprovalPolicy>,
    pub automated_trigger_safeguards: AutomatedTriggerSafeguards,
}

impl GuardrailPolicy {
    /// Resolves whether an interactive launch for `agent` in `workdir` is allowed to auto-approve.
    pub fn should_auto_approve_interactive(&self, agent: &str, workdir: &Path) -> bool {
        let effective = self
            .per_agent_overrides
            .get(agent)
            .copied()
            .unwrap_or(self.default_policy);

        match effective {
            ApprovalPolicy::AskEveryTime => false,
            ApprovalPolicy::AutoApproveAll => true,
            ApprovalPolicy::AllowlistedWorkspacesOnly => self
                .allowlisted_workspaces
                .iter()
                .any(|allowed| workdir.starts_with(allowed)),
        }
    }

    /// Resolves whether an automated coredump diagnosis session may auto-approve tool writes.
    pub fn should_auto_approve_coredump(&self, workdir: &Path) -> bool {
        match self.automated_trigger_safeguards.coredump_diagnosis {
            ApprovalPolicy::AskEveryTime => false,
            ApprovalPolicy::AutoApproveAll => true,
            ApprovalPolicy::AllowlistedWorkspacesOnly => self
                .allowlisted_workspaces
                .iter()
                .any(|allowed| workdir.starts_with(allowed)),
        }
    }
}

/// Root Space Tether configuration persisted in COSMIC-compatible per-key RON files under
/// `~/.config/cosmic/io.github.jemraider21.SpaceTether/v1/`.
///
/// Never stores API keys or OAuth tokens; secrets live exclusively in Linux Secret Service via `oo7`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceTetherConfig {
    pub default_agent: String,
    pub terminal: TerminalProfile,
    pub fallback_workdir: PathBuf,
    pub interaction_mode: InteractionMode,
    pub guardrails: GuardrailPolicy,
    pub providers: Vec<ProviderConfig>,
    pub muted_apps: Vec<String>,
    pub sync_repo: PathBuf,
    pub theme_sync_enabled: bool,
}

impl Default for SpaceTetherConfig {
    fn default() -> Self {
        let fallback_workdir =
            paths::default_fallback_workdir().unwrap_or_else(|_| PathBuf::from("Work"));
        let sync_repo = paths::default_sync_dir()
            .unwrap_or_else(|_| PathBuf::from(".local/share/space-tether/sync"));

        Self {
            default_agent: "claude".to_string(),
            terminal: TerminalProfile::default(),
            fallback_workdir,
            interaction_mode: InteractionMode::TerminalTui,
            guardrails: GuardrailPolicy::default(),
            providers: default_providers(),
            muted_apps: Vec::new(),
            sync_repo,
            theme_sync_enabled: true,
        }
    }
}

/// Default provider profiles covering CLI harnesses, free cloud tiers, and local inference servers.
pub fn default_providers() -> Vec<ProviderConfig> {
    vec![
        ProviderConfig {
            id: "claude".to_string(),
            display_name: "Claude Code".to_string(),
            adapter: ProviderAdapterKind::AnthropicCompatible,
            base_url: "https://api.anthropic.com".to_string(),
            default_model: Some("claude-sonnet-4-5".to_string()),
            cli_binary: Some("claude".to_string()),
            auth_mode: AuthMode::CliDelegated,
            enabled: true,
        },
        ProviderConfig {
            id: "codex".to_string(),
            display_name: "OpenAI Codex".to_string(),
            adapter: ProviderAdapterKind::OpenAiCompatible,
            base_url: "https://api.openai.com/v1".to_string(),
            default_model: Some("gpt-5-codex".to_string()),
            cli_binary: Some("codex".to_string()),
            auth_mode: AuthMode::CliDelegated,
            enabled: true,
        },
        ProviderConfig {
            id: "gemini".to_string(),
            display_name: "Google Gemini (AI Studio)".to_string(),
            adapter: ProviderAdapterKind::GoogleGemini,
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            default_model: Some("gemini-2.5-flash".to_string()),
            cli_binary: Some("gemini".to_string()),
            auth_mode: AuthMode::SecretService,
            enabled: true,
        },
        ProviderConfig {
            id: "opencode".to_string(),
            display_name: "OpenCode".to_string(),
            adapter: ProviderAdapterKind::OpenAiCompatible,
            base_url: "http://localhost:11434/v1".to_string(),
            default_model: None,
            cli_binary: Some("opencode".to_string()),
            auth_mode: AuthMode::CliDelegated,
            enabled: true,
        },
        ProviderConfig {
            id: "mistral".to_string(),
            display_name: "Mistral (Experiment Tier)".to_string(),
            adapter: ProviderAdapterKind::OpenAiCompatible,
            base_url: "https://api.mistral.ai/v1".to_string(),
            default_model: Some("mistral-small-latest".to_string()),
            cli_binary: None,
            auth_mode: AuthMode::SecretService,
            enabled: false,
        },
        ProviderConfig {
            id: "ollama".to_string(),
            display_name: "Ollama (Local)".to_string(),
            adapter: ProviderAdapterKind::OpenAiCompatible,
            base_url: "http://localhost:11434/v1".to_string(),
            default_model: Some("qwen3.5:4b".to_string()),
            cli_binary: Some("ollama".to_string()),
            auth_mode: AuthMode::None,
            enabled: true,
        },
        ProviderConfig {
            id: "lmstudio".to_string(),
            display_name: "LM Studio (Local)".to_string(),
            adapter: ProviderAdapterKind::OpenAiCompatible,
            base_url: "http://localhost:1234/v1".to_string(),
            default_model: None,
            cli_binary: None,
            auth_mode: AuthMode::None,
            enabled: true,
        },
    ]
}

impl SpaceTetherConfig {
    /// Loads configuration from the default COSMIC RON directory, falling back to defaults for any missing keys.
    pub fn load_or_default() -> Result<Self> {
        let dir = paths::cosmic_config_dir()?;
        Self::load_from_dir(&dir)
    }

    /// Loads configuration from a specific directory using COSMIC's per-key RON file layout.
    pub fn load_from_dir(dir: &Path) -> Result<Self> {
        let mut cfg = Self::default();
        if !dir.exists() {
            return Ok(cfg);
        }

        if let Some(v) = read_ron_key(dir, "default_agent")? {
            cfg.default_agent = v;
        }
        if let Some(v) = read_ron_key(dir, "terminal")? {
            cfg.terminal = v;
        }
        if let Some(v) = read_ron_key(dir, "fallback_workdir")? {
            cfg.fallback_workdir = v;
        }
        if let Some(v) = read_ron_key(dir, "interaction_mode")? {
            cfg.interaction_mode = v;
        }
        if let Some(v) = read_ron_key(dir, "guardrails")? {
            cfg.guardrails = v;
        }
        if let Some(v) = read_ron_key(dir, "providers")? {
            cfg.providers = v;
        }
        if let Some(v) = read_ron_key(dir, "muted_apps")? {
            cfg.muted_apps = v;
        }
        if let Some(v) = read_ron_key(dir, "sync_repo")? {
            cfg.sync_repo = v;
        }
        if let Some(v) = read_ron_key(dir, "theme_sync_enabled")? {
            cfg.theme_sync_enabled = v;
        }

        Ok(cfg)
    }

    /// Saves all configuration keys to the default COSMIC RON directory with backup + RON validation.
    pub fn save(&self) -> Result<()> {
        let dir = paths::cosmic_config_dir()?;
        self.save_to_dir(&dir)
    }

    /// Saves all configuration keys to a directory using COSMIC's per-key RON layout.
    /// Each write snapshots any existing file, validates serialized RON syntax, and replaces atomically.
    pub fn save_to_dir(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)
            .with_context(|| format!("failed to create config directory {}", dir.display()))?;

        write_ron_key_safe(dir, "default_agent", &self.default_agent)?;
        write_ron_key_safe(dir, "terminal", &self.terminal)?;
        write_ron_key_safe(dir, "fallback_workdir", &self.fallback_workdir)?;
        write_ron_key_safe(dir, "interaction_mode", &self.interaction_mode)?;
        write_ron_key_safe(dir, "guardrails", &self.guardrails)?;
        write_ron_key_safe(dir, "providers", &self.providers)?;
        write_ron_key_safe(dir, "muted_apps", &self.muted_apps)?;
        write_ron_key_safe(dir, "sync_repo", &self.sync_repo)?;
        write_ron_key_safe(dir, "theme_sync_enabled", &self.theme_sync_enabled)?;
        Ok(())
    }

    /// Resolves the effective working directory when launching an agent:
    /// if `requested` is `None` and the current directory is `$HOME`, falls back to `self.fallback_workdir` (`~/Work`).
    pub fn resolve_workdir(&self, requested: Option<&Path>, current_dir: &Path) -> PathBuf {
        if let Some(dir) = requested {
            return dir.to_path_buf();
        }
        if let Ok(home) = paths::home_dir()
            && current_dir == home
        {
            return self.fallback_workdir.clone();
        }
        current_dir.to_path_buf()
    }

    /// Finds a configured provider profile by its `id`.
    pub fn find_provider(&self, id: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|p| p.id == id)
    }
}

/// Validates every RON key file inside `dir`, returning the list of validated key names.
pub fn validate_ron_dir(dir: &Path) -> Result<Vec<String>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut validated = Vec::new();
    for entry in fs::read_dir(dir)
        .with_context(|| format!("failed to read config directory {}", dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name.ends_with(".bak") {
            continue;
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed to read RON file {}", path.display()))?;
        ron::from_str::<ron::Value>(&raw)
            .with_context(|| format!("invalid RON syntax in {}", path.display()))?;
        validated.push(name.to_string());
    }
    validated.sort();
    Ok(validated)
}

fn read_ron_key<T: DeserializeOwned>(dir: &Path, key: &str) -> Result<Option<T>> {
    let path = dir.join(key);
    if !path.exists() {
        return Ok(None);
    }
    let contents = fs::read_to_string(&path)
        .with_context(|| format!("failed to read RON key '{}'", path.display()))?;
    let value = ron::from_str::<T>(&contents)
        .with_context(|| format!("failed to parse RON key '{}'", path.display()))?;
    Ok(Some(value))
}

/// RON Config Safety Net:
/// 1. Serialize to pretty RON and round-trip parse-validate with `ron`.
/// 2. Snapshot existing target file into `.snapshots/<key>.bak` before overwriting.
/// 3. Write to a temporary file in the same directory and atomically persist.
pub fn write_ron_key_safe<T: Serialize + DeserializeOwned>(
    dir: &Path,
    key: &str,
    value: &T,
) -> Result<()> {
    let pretty = PrettyConfig::new()
        .struct_names(false)
        .enumerate_arrays(false);
    let serialized = ron::ser::to_string_pretty(value, pretty)
        .with_context(|| format!("failed to serialize RON key '{key}'"))?;

    // Validate RON syntax and schema round-trip before touching disk.
    ron::from_str::<T>(&serialized)
        .with_context(|| format!("RON round-trip validation failed for key '{key}'"))?;

    let target = dir.join(key);
    if target.exists() {
        let snapshot_dir = dir.join(".snapshots");
        fs::create_dir_all(&snapshot_dir).with_context(|| {
            format!(
                "failed to create snapshot directory {}",
                snapshot_dir.display()
            )
        })?;
        let backup = snapshot_dir.join(format!("{key}.bak"));
        fs::copy(&target, &backup).with_context(|| {
            format!(
                "failed to snapshot {} to {}",
                target.display(),
                backup.display()
            )
        })?;
    }

    let mut tmp = NamedTempFile::new_in(dir)
        .with_context(|| format!("failed to create temp file in {}", dir.display()))?;
    tmp.write_all(serialized.as_bytes())
        .and_then(|_| tmp.write_all(b"\n"))
        .and_then(|_| tmp.flush())
        .with_context(|| format!("failed to write temp RON file for '{key}'"))?;

    tmp.persist(&target)
        .map_err(|e| e.error)
        .with_context(|| format!("failed to atomically replace {}", target.display()))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn round_trip_save_load_and_snapshot() {
        let tmp = TempDir::new().expect("temp dir");
        let mut cfg = SpaceTetherConfig {
            default_agent: "codex".to_string(),
            muted_apps: vec!["cargo".to_string()],
            ..Default::default()
        };
        cfg.guardrails
            .per_agent_overrides
            .insert("ollama".to_string(), ApprovalPolicy::AutoApproveAll);

        cfg.save_to_dir(tmp.path()).expect("initial save");
        let loaded = SpaceTetherConfig::load_from_dir(tmp.path()).expect("load");
        assert_eq!(cfg, loaded);

        // Saving again should snapshot previous values into .snapshots/
        cfg.default_agent = "gemini".to_string();
        cfg.save_to_dir(tmp.path()).expect("second save");
        let backup = fs::read_to_string(tmp.path().join(".snapshots/default_agent.bak"))
            .expect("backup exists");
        assert!(backup.contains("codex"));

        let validated = validate_ron_dir(tmp.path()).expect("validate dir");
        assert!(validated.contains(&"default_agent".to_string()));
        assert!(validated.contains(&"guardrails".to_string()));
    }

    #[test]
    fn guardrails_keep_coredump_safe_even_with_interactive_auto_approve() {
        let mut policy = GuardrailPolicy {
            default_policy: ApprovalPolicy::AutoApproveAll,
            ..Default::default()
        };
        policy
            .per_agent_overrides
            .insert("claude".to_string(), ApprovalPolicy::AskEveryTime);

        let workdir = Path::new("/tmp/project");
        assert!(policy.should_auto_approve_interactive("ollama", workdir));
        assert!(!policy.should_auto_approve_interactive("claude", workdir));
        assert!(!policy.should_auto_approve_coredump(workdir));
    }

    #[test]
    fn fallback_workdir_triggers_only_from_home() {
        let cfg = SpaceTetherConfig::default();
        let home = paths::home_dir().expect("home");
        assert_eq!(cfg.resolve_workdir(None, &home), cfg.fallback_workdir);

        let project = PathBuf::from("/tmp/my-repo");
        assert_eq!(cfg.resolve_workdir(None, &project), project);
        assert_eq!(
            cfg.resolve_workdir(Some(&project), &home),
            project
        );
    }
}
