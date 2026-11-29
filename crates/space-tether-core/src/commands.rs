use anyhow::{Context, Result, anyhow, bail};
use chrono::Utc;
use serde::Serialize;
use space_tether_common::{
    AuthMode, CommandSpec, HardwareProfile, ProviderPromptRequest, SecretStore, SessionStatus,
    SpaceTetherConfig, UsageSnapshot, WatchEvent, config, default_runner, ipc, paths, providers,
    registry, skills, sync::GitSyncRepo, usage,
};
use std::env;
use std::io::{self, Read};
use std::path::PathBuf;

pub async fn cmd_launch(
    agent: Option<String>,
    workdir: Option<PathBuf>,
    in_terminal: bool,
    dry_run: bool,
    extra_args: Vec<String>,
) -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let agent_id = agent.unwrap_or_else(|| cfg.default_agent.clone());
    let cwd = env::current_dir().context("unable to read current working directory")?;
    let resolved_workdir = cfg.resolve_workdir(workdir.as_deref(), &cwd);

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
    agent_cmd.extend(extra_args);

    let spec = if in_terminal {
        let terminal = resolve_terminal(&cfg);
        let term_args = terminal.build_command_args(&agent_cmd);
        CommandSpec::new(terminal.binary)
            .args(term_args)
            .workdir(&resolved_workdir)
    } else {
        CommandSpec::new(&agent_cmd[0])
            .args(agent_cmd.iter().skip(1).cloned())
            .workdir(&resolved_workdir)
    };

    if dry_run {
        println!("Agent: {agent_id}");
        println!("Workdir: {}", resolved_workdir.display());
        println!("Auto-approve: {auto_approve}");
        println!("Command: {} {}", spec.program, spec.args.join(" "));
        return Ok(());
    }

    if !resolved_workdir.exists() {
        std::fs::create_dir_all(&resolved_workdir).with_context(|| {
            format!(
                "failed to create fallback working directory {}",
                resolved_workdir.display()
            )
        })?;
    }

    let runner = default_runner();
    if in_terminal {
        let pid = runner.spawn_detached(&spec).await?;
        println!(
            "Launched {agent_id} in {} (workdir: {}, pid: {:?})",
            spec.program,
            resolved_workdir.display(),
            pid
        );
    } else {
        let code = runner.status(&spec).await?;
        if code != 0 {
            bail!("agent '{agent_id}' exited with status {code}");
        }
    }
    Ok(())
}

fn auto_approve_flag_for(binary: &str) -> Option<&'static str> {
    match binary {
        "claude" => Some("--dangerously-skip-permissions"),
        "codex" => Some("--full-auto"),
        "gemini" => Some("--yolo"),
        _ => None,
    }
}

fn resolve_terminal(cfg: &SpaceTetherConfig) -> space_tether_common::TerminalProfile {
    let detected = registry::detect_installed_terminals();
    if detected.iter().any(|t| t.binary == cfg.terminal.binary) {
        return cfg.terminal.clone();
    }
    detected
        .into_iter()
        .next()
        .unwrap_or_else(|| cfg.terminal.clone())
}

pub async fn cmd_prompt(
    text: String,
    agent: Option<String>,
    model_override: Option<String>,
    direct_api: bool,
) -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let agent_id = agent.unwrap_or_else(|| cfg.default_agent.clone());
    let provider = cfg.find_provider(&agent_id).cloned();

    if !direct_api
        && let Some(prov) = &provider
        && prov.auth_mode == AuthMode::CliDelegated
        && let Some(cli_bin) = &prov.cli_binary
    {
        let runner = default_runner();
        let spec = build_cli_prompt_spec(cli_bin, &text);
        let code = runner.status(&spec).await?;
        if code != 0 {
            bail!("CLI prompt runner '{cli_bin}' exited with status {code}");
        }
        return Ok(());
    }

    let prov = provider.ok_or_else(|| {
        anyhow!("unknown provider '{agent_id}'; configure it in COSMIC RON config first")
    })?;

    let model = model_override
        .or_else(|| prov.default_model.clone())
        .ok_or_else(|| {
            anyhow!(
                "no model specified for provider '{}' (pass --model <id>)",
                prov.id
            )
        })?;

    let api_key = resolve_provider_secret(&prov.id, prov.auth_mode).await?;
    let response = providers::run_provider_prompt(
        &prov,
        &ProviderPromptRequest {
            prompt: text,
            model,
            api_key,
        },
    )
    .await?;

    println!("{response}");
    Ok(())
}

fn build_cli_prompt_spec(cli_bin: &str, prompt: &str) -> CommandSpec {
    match cli_bin {
        "claude" => CommandSpec::new("claude").args(["-p", prompt]),
        "codex" => CommandSpec::new("codex").args(["exec", prompt]),
        "gemini" => CommandSpec::new("gemini").args(["-p", prompt]),
        "opencode" => CommandSpec::new("opencode").args(["run", prompt]),
        other => CommandSpec::new(other).arg(prompt),
    }
}

async fn resolve_provider_secret(provider_id: &str, mode: AuthMode) -> Result<Option<String>> {
    if mode == AuthMode::None {
        return Ok(None);
    }

    // Check Linux Secret Service first (oo7)
    if let Ok(store) = SecretStore::connect().await
        && let Ok(Some(secret)) = store.get_secret(provider_id).await
    {
        return Ok(Some(secret));
    }

    // Fallback to standard environment variables if present
    let env_key = match provider_id {
        "gemini" => "GEMINI_API_KEY",
        "claude" => "ANTHROPIC_API_KEY",
        "codex" => "OPENAI_API_KEY",
        "mistral" => "MISTRAL_API_KEY",
        _ => "",
    };
    if !env_key.is_empty()
        && let Ok(val) = env::var(env_key)
        && !val.is_empty()
    {
        return Ok(Some(val));
    }

    Ok(None)
}

pub fn cmd_default(name: Option<String>) -> Result<()> {
    let mut cfg = SpaceTetherConfig::load_or_default()?;
    match name {
        None => {
            println!("{}", cfg.default_agent);
        }
        Some(new_default) => {
            cfg.default_agent = new_default.clone();
            cfg.save()?;
            println!("Default agent set to '{new_default}'");
        }
    }
    Ok(())
}

pub async fn cmd_usage_sync(no_git: bool, emit_json: bool) -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let now = Utc::now();
    let local_record = usage::collect_local_host_usage(now);

    let snapshot = if !no_git && cfg.sync_repo.join(".git").exists() {
        let repo = GitSyncRepo::new(cfg.sync_repo.clone());
        let runner = default_runner();
        // Graceful degradation: continue even if network/remote pull fails offline.
        if let Err(err) = repo.pull_rebase(runner.as_ref()).await {
            tracing::warn!("git sync pull skipped: {err}");
        }
        repo.write_host_usage(&local_record)?;
        repo.load_and_merge_usage()?
    } else {
        UsageSnapshot::merge_hosts(&[local_record])
    };

    snapshot.write_atomic_default()?;

    if emit_json {
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
    } else {
        let cache_file = paths::usage_cache_file()?;
        println!(
            "Updated {} ({} host(s), {} provider(s))",
            cache_file.display(),
            snapshot.hosts.len(),
            snapshot.providers.len()
        );
        for p in &snapshot.providers {
            println!(
                "  - {:<14} 5h: {:>8} tok | 7d: {:>8} tok ({})",
                p.display_name, p.session_5h_tokens, p.weekly_tokens, p.source
            );
        }
    }
    Ok(())
}

pub fn cmd_skills_sync(source: Option<PathBuf>) -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let source_dir = skills::resolve_skills_source_dir(source.as_deref(), &cfg.sync_repo)
        .ok_or_else(|| {
            anyhow!(
                "could not locate skills directory; pass --source <path> or run from the space-tether workspace"
            )
        })?;
    let targets = skills::default_harness_skill_dirs()?;
    let report = skills::sync_skills_to_targets(&source_dir, &targets)?;

    println!(
        "Synced {} skill(s) from {}:",
        report.skills_found.len(),
        report.source_dir.display()
    );
    for skill in &report.skills_found {
        println!("  - {skill}");
    }
    println!("Target symlinks updated: {}", report.linked_targets.len());
    Ok(())
}

pub async fn cmd_watch_report(
    session_id: String,
    agent: String,
    status: SessionStatus,
    reason: Option<String>,
    workdir: Option<PathBuf>,
    tmux_pane: Option<String>,
) -> Result<()> {
    let event = WatchEvent {
        session_id,
        agent,
        status,
        reason,
        workdir: workdir.or_else(|| env::current_dir().ok()),
        tmux_pane: tmux_pane.or_else(|| env::var("TMUX_PANE").ok()),
        pid: Some(std::process::id()),
        timestamp: Utc::now(),
    };
    ipc::send_watch_event(&event).await?;
    Ok(())
}

#[derive(Debug, Serialize)]
struct DiscoveryReport {
    hardware: HardwareProfile,
    tools: Vec<space_tether_common::ToolDetection>,
    local_models: Vec<space_tether_common::DiscoveredModel>,
    recommendations: Vec<space_tether_common::ModelRecommendation>,
}

pub async fn cmd_discover(emit_json: bool) -> Result<()> {
    let hardware = HardwareProfile::detect();
    let tools = registry::detect_all_tools();
    let local_models = providers::discover_local_models(&[]).await;
    let recommendations = hardware.recommended_defaults();

    if !local_models.is_empty() {
        let _ = providers::save_models_cache(&local_models);
    }

    let report = DiscoveryReport {
        hardware,
        tools,
        local_models,
        recommendations,
    };

    if emit_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!(
        "Hardware: {} MiB RAM total ({} MiB available){}",
        report.hardware.total_ram_mib,
        report.hardware.available_ram_mib,
        if report.hardware.constrained_cpu_laptop {
            " [<= 8 GB CPU-friendly defaults active]"
        } else {
            ""
        }
    );

    println!("\nInstalled Tools & Terminals:");
    for t in &report.tools {
        if t.installed {
            println!(
                "  [installed] {:<16} via {:<13} ({})",
                t.descriptor.display_name,
                t.detected_via.as_deref().unwrap_or("unknown"),
                t.resolved_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            );
        } else {
            println!("  [missing]   {:<16}", t.descriptor.display_name);
        }
    }

    println!("\nLocal Models (Ollama / LM Studio):");
    if report.local_models.is_empty() {
        println!("  None detected on localhost:11434 or localhost:1234");
    } else {
        for m in &report.local_models {
            println!(
                "  - [{}] {} ({}, {})",
                m.provider_id,
                m.id,
                m.parameter_size.as_deref().unwrap_or("?"),
                m.quantization.as_deref().unwrap_or("?")
            );
        }
    }

    println!("\nRecommended Zero-Cost Defaults:");
    for rec in &report.recommendations {
        let size = rec
            .approx_size_gb
            .as_deref()
            .map(|s| format!(" [{s}]"))
            .unwrap_or_default();
        println!("  - {}{size} — {}", rec.model_name, rec.rationale);
    }

    Ok(())
}

pub async fn cmd_sync_init(remote: Option<String>) -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let repo = GitSyncRepo::new(cfg.sync_repo.clone());
    let runner = default_runner();
    repo.init(runner.as_ref(), remote.as_deref()).await?;
    repo.export_config(&cfg)?;

    if let Some(src_skills) = skills::resolve_skills_source_dir(None, &cfg.sync_repo)
        && src_skills != repo.skills_dir()
    {
        let _ = repo.import_skills_from(&src_skills);
    }

    println!("Initialized Git sync repository at {}", repo.root.display());
    Ok(())
}

pub async fn cmd_sync_pull() -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let repo = GitSyncRepo::new(cfg.sync_repo.clone());
    let runner = default_runner();
    let pulled = repo.pull_rebase(runner.as_ref()).await?;
    if pulled {
        println!("Pulled and rebased {}", repo.root.display());
    } else {
        println!(
            "Sync repo {} has no origin remote configured; nothing to pull.",
            repo.root.display()
        );
    }
    Ok(())
}

pub async fn cmd_sync_push(message: String) -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let repo = GitSyncRepo::new(cfg.sync_repo.clone());
    let runner = default_runner();
    repo.export_config(&cfg)?;
    let committed = repo.commit_and_push(runner.as_ref(), &message).await?;
    if committed {
        println!("Committed and synced {}", repo.root.display());
    } else {
        println!("No changes to sync in {}", repo.root.display());
    }
    Ok(())
}

pub fn cmd_sync_status() -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let repo = GitSyncRepo::new(cfg.sync_repo.clone());
    println!("Sync repository: {}", repo.root.display());
    println!("Initialized: {}", repo.is_git_repo());
    Ok(())
}

pub async fn cmd_secret_set(provider: String, value: Option<String>) -> Result<()> {
    let secret = match value {
        Some(v) => v,
        None => {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .context("failed to read secret from stdin")?;
            buf.trim().to_string()
        }
    };
    if secret.is_empty() {
        bail!("secret value cannot be empty");
    }
    let store = SecretStore::connect().await?;
    store.set_secret(&provider, &secret).await?;
    println!("Stored credential for '{provider}' in Linux Secret Service.");
    Ok(())
}

pub async fn cmd_secret_status(provider: String) -> Result<()> {
    let store = SecretStore::connect().await?;
    let present = store.has_secret(&provider).await?;
    println!(
        "Credential for '{provider}': {}",
        if present { "present" } else { "not set" }
    );
    Ok(())
}

pub async fn cmd_secret_delete(provider: String) -> Result<()> {
    let store = SecretStore::connect().await?;
    store.delete_secret(&provider).await?;
    println!("Deleted credential for '{provider}' from Linux Secret Service.");
    Ok(())
}

pub fn cmd_config_path() -> Result<()> {
    println!("{}", paths::cosmic_config_dir()?.display());
    Ok(())
}

pub fn cmd_config_init() -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    cfg.save()?;
    println!(
        "Wrote validated RON configuration to {}",
        paths::cosmic_config_dir()?.display()
    );
    Ok(())
}

pub fn cmd_config_show() -> Result<()> {
    let cfg = SpaceTetherConfig::load_or_default()?;
    let pretty = ron::ser::PrettyConfig::new().struct_names(false);
    println!("{}", ron::ser::to_string_pretty(&cfg, pretty)?);
    Ok(())
}

pub fn cmd_config_validate() -> Result<()> {
    let dir = paths::cosmic_config_dir()?;
    let keys = config::validate_ron_dir(&dir)?;
    if keys.is_empty() {
        println!(
            "No RON config files found yet in {} (run `tether config init` to create defaults).",
            dir.display()
        );
    } else {
        println!("Validated {} RON config file(s) in {}:", keys.len(), dir.display());
        for k in keys {
            println!("  - {k}");
        }
    }
    Ok(())
}
