use anyhow::{Context, Result, bail};
use std::env;
use std::path::{Path, PathBuf};

use crate::config::{SpaceTetherConfig, TerminalProfile};
use crate::ipc::CrashEvent;
use crate::registry::{InstallMethod, ToolDescriptor, detect_installed_terminals};
use crate::runner::{CommandRunner, CommandSpec};

/// Resolves the best available terminal emulator profile (preferring configured terminal if installed).
pub fn resolve_terminal_profile(cfg: &SpaceTetherConfig) -> TerminalProfile {
    let detected = detect_installed_terminals();
    if detected.iter().any(|t| t.binary == cfg.terminal.binary) {
        return cfg.terminal.clone();
    }
    detected
        .into_iter()
        .next()
        .unwrap_or_else(|| cfg.terminal.clone())
}

/// Returns the CLI auto-approve flag for known coding agent harnesses.
pub fn auto_approve_flag_for(binary: &str) -> Option<&'static str> {
    match binary {
        "claude" => Some("--dangerously-skip-permissions"),
        "codex" => Some("--full-auto"),
        "gemini" => Some("--yolo"),
        _ => None,
    }
}

/// Builds the `CommandSpec` to launch an agent inside the configured terminal emulator window.
pub fn build_terminal_agent_spec(
    cfg: &SpaceTetherConfig,
    agent_override: Option<&str>,
    workdir_override: Option<&Path>,
    extra_args: &[String],
) -> (String, PathBuf, bool, CommandSpec) {
    let agent_id = agent_override
        .map(ToString::to_string)
        .unwrap_or_else(|| cfg.default_agent.clone());

    let cwd = env::current_dir().unwrap_or_else(|_| cfg.fallback_workdir.clone());
    let resolved_workdir = cfg.resolve_workdir(workdir_override, &cwd);

    let binary = cfg
        .find_provider(&agent_id)
        .and_then(|p| p.cli_binary.clone())
        .unwrap_or_else(|| agent_id.clone());

    let auto_approve = cfg
        .guardrails
        .should_auto_approve_interactive(&agent_id, &resolved_workdir);

    let mut agent_cmd = vec![binary.clone()];
    if auto_approve && let Some(flag) = auto_approve_flag_for(&binary) {
        agent_cmd.push(flag.to_string());
    }
    agent_cmd.extend(extra_args.iter().cloned());

    let terminal = resolve_terminal_profile(cfg);
    let term_args = terminal.build_command_args(&agent_cmd);
    let spec = CommandSpec::new(terminal.binary)
        .args(term_args)
        .workdir(&resolved_workdir);

    (agent_id, resolved_workdir, auto_approve, spec)
}

/// Spawns the default or specified agent inside a detached terminal window.
pub async fn spawn_agent_in_terminal(
    cfg: &SpaceTetherConfig,
    agent_override: Option<&str>,
    workdir_override: Option<&Path>,
    extra_args: &[String],
    runner: &dyn CommandRunner,
) -> Result<Option<u32>> {
    let (_agent, workdir, _auto, spec) =
        build_terminal_agent_spec(cfg, agent_override, workdir_override, extra_args);
    if !workdir.exists() {
        let _ = std::fs::create_dir_all(&workdir);
    }
    runner.spawn_detached(&spec).await
}

/// Spawns the configured terminal running the default coding agent pre-loaded with the
/// `diagnose-crash` skill prompt and exact `coredumpctl` PID.
/// Respects `guardrails.should_auto_approve_coredump` (defaults to read-only / ask-first).
pub async fn spawn_crash_diagnosis(
    cfg: &SpaceTetherConfig,
    crash: &CrashEvent,
    runner: &dyn CommandRunner,
) -> Result<Option<u32>> {
    let agent_id = cfg.default_agent.clone();
    let binary = cfg
        .find_provider(&agent_id)
        .and_then(|p| p.cli_binary.clone())
        .unwrap_or_else(|| agent_id.clone());

    let workdir = cfg.fallback_workdir.clone();
    if !workdir.exists() {
        let _ = std::fs::create_dir_all(&workdir);
    }

    let prompt = format!(
        "Use the diagnose-crash skill to inspect systemd-coredump PID {} ({} crashed with {}). \
         Run `coredumpctl info {}` and extract a backtrace via gdb in batch mode, then summarize \
         the root cause and recommended fix.",
        crash.pid, crash.executable, crash.signal, crash.pid
    );

    let mut agent_cmd = vec![binary.clone()];
    if cfg.guardrails.should_auto_approve_coredump(&workdir)
        && let Some(flag) = auto_approve_flag_for(&binary)
    {
        agent_cmd.push(flag.to_string());
    }

    match binary.as_str() {
        "claude" | "gemini" => {
            agent_cmd.push(prompt);
        }
        "codex" => {
            agent_cmd.push(prompt);
        }
        "opencode" => {
            agent_cmd.push("--prompt".to_string());
            agent_cmd.push(prompt);
        }
        _ => {
            agent_cmd.push(prompt);
        }
    }

    let terminal = resolve_terminal_profile(cfg);
    let term_args = terminal.build_command_args(&agent_cmd);
    let spec = CommandSpec::new(terminal.binary)
        .args(term_args)
        .workdir(&workdir);

    runner.spawn_detached(&spec).await
}

/// Opens `space-tether-app` directly to a specific page (e.g. `overview`, `agents`, `skills`, `crash`, `chat`).
pub async fn spawn_desktop_hub(page: Option<&str>, runner: &dyn CommandRunner) -> Result<Option<u32>> {
    let mut spec = CommandSpec::new("space-tether-app");
    if let Some(p) = page {
        spec = spec.args(["--page", p]);
    }
    runner.spawn_detached(&spec).await
}

/// Installs a missing tool from the Declarative Tool Registry (`mise` for CLIs, `flatpak` for desktop apps).
pub async fn install_tool(tool: &ToolDescriptor, runner: &dyn CommandRunner) -> Result<String> {
    match &tool.install_method {
        InstallMethod::Mise { package } => {
            let out = runner
                .output(&CommandSpec::new("mise").args(["use", "-g", package]))
                .await
                .with_context(|| format!("failed to invoke `mise` to install {}", tool.display_name))?;
            if !out.success() {
                bail!("mise install failed: {}", out.stderr.trim());
            }
            Ok(format!("Installed {} via mise ({package})", tool.display_name))
        }
        InstallMethod::Flatpak { app_id } => {
            let out = runner
                .output(&CommandSpec::new("flatpak").args(["install", "-y", app_id]))
                .await
                .with_context(|| format!("failed to invoke `flatpak` for {app_id}"))?;
            if !out.success() {
                bail!("flatpak install failed: {}", out.stderr.trim());
            }
            Ok(format!("Installed {} via Flatpak ({app_id})", tool.display_name))
        }
        InstallMethod::WebAppFallback { url } => {
            let _ = runner
                .spawn_detached(&CommandSpec::new("xdg-open").arg(url))
                .await;
            Ok(format!("Opened download page for {}: {url}", tool.display_name))
        }
        InstallMethod::SystemPackage { hint } => {
            Ok(format!("Manual install required: {hint}"))
        }
    }
}
