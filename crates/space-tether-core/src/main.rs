mod commands;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use space_tether_common::SessionStatus;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "tether",
    version,
    about = "Space Tether CLI — COSMIC Desktop AI coding agent launcher, prompt runner, and sync utility"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Launch the default or specified coding agent in the resolved working directory.
    Launch {
        /// Agent/provider ID to launch (defaults to configured `default_agent`).
        agent: Option<String>,
        /// Explicit working directory (defaults to current dir, or ~/Work when invoked from $HOME).
        #[arg(short, long)]
        workdir: Option<PathBuf>,
        /// Spawn inside the configured terminal emulator window instead of the current terminal.
        #[arg(long)]
        in_terminal: bool,
        /// Print the resolved launch command and guardrail decision without executing.
        #[arg(long)]
        dry_run: bool,
        /// Extra arguments forwarded to the agent CLI.
        #[arg(last = true)]
        extra_args: Vec<String>,
    },

    /// Run a non-interactive prompt via a CLI agent or direct Rust provider adapter.
    Prompt {
        /// Prompt text to send.
        text: String,
        /// Override target agent/provider ID.
        #[arg(short, long)]
        agent: Option<String>,
        /// Override model ID for API adapters.
        #[arg(short, long)]
        model: Option<String>,
        /// Force using the direct HTTP provider adapter instead of CLI delegation.
        #[arg(long)]
        direct_api: bool,
    },

    /// View or set the default coding agent stored in COSMIC RON configuration.
    Default {
        /// Optional new default agent ID (e.g. claude, codex, gemini, opencode, ollama).
        name: Option<String>,
    },

    /// Poll local provider logs/APIs, merge multi-machine Git sync records, and atomically write usage.json.
    UsageSync {
        /// Skip Git sync pull/merge and only write local host usage.
        #[arg(long)]
        no_git: bool,
        /// Print the resulting UsageSnapshot JSON to stdout.
        #[arg(long)]
        json: bool,
    },

    /// Manage portable agent skills shared across Claude Code, Codex, and OpenCode.
    Skills {
        #[command(subcommand)]
        action: SkillsAction,
    },

    /// Send a blocked/running session status update to space-tether-watch via Unix socket.
    WatchReport {
        /// Unique agent session identifier.
        #[arg(long)]
        session: String,
        /// Agent name (e.g. claude, codex, opencode).
        #[arg(long)]
        agent: String,
        /// Current session state.
        #[arg(long, value_enum)]
        status: CliSessionStatus,
        /// Optional human-readable reason (e.g. "Awaiting bash approval").
        #[arg(long)]
        reason: Option<String>,
        /// Optional working directory of the session.
        #[arg(long)]
        workdir: Option<PathBuf>,
        /// Optional tmux pane ID (e.g. %1) for window/pane focusing.
        #[arg(long)]
        tmux_pane: Option<String>,
    },

    /// Discover local Ollama/LM Studio models, installed CLIs, terminals, and hardware-aware defaults.
    Discover {
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },

    /// Manage the Git-based multi-machine sync repository (~/.local/share/space-tether/sync).
    Sync {
        #[command(subcommand)]
        action: SyncAction,
    },

    /// Manage provider API keys in Linux Secret Service (GNOME Keyring / KWallet via oo7).
    Secret {
        #[command(subcommand)]
        action: SecretAction,
    },

    /// Inspect, initialize, or validate COSMIC RON configuration files.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Debug, Subcommand)]
enum SkillsAction {
    /// Symlink portable skills into ~/.claude/skills, ~/.codex/skills, and ~/.config/opencode/skills.
    Sync {
        /// Optional custom skills source directory.
        #[arg(long)]
        source: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum SyncAction {
    /// Initialize the local Git sync repository and optionally configure an origin remote.
    Init {
        /// Optional Git remote URL for origin.
        #[arg(long)]
        remote: Option<String>,
    },
    /// Export non-secret RON config and pull/rebase from origin.
    Pull,
    /// Export non-secret RON config, commit local changes, and push to origin.
    Push {
        /// Optional commit message.
        #[arg(short, long, default_value = "space-tether: sync preferences and usage")]
        message: String,
    },
    /// Show sync repository status and path.
    Status,
}

#[derive(Debug, Subcommand)]
enum SecretAction {
    /// Store a provider API key or token in Linux Secret Service (reads from --value or stdin).
    Set {
        provider: String,
        #[arg(long)]
        value: Option<String>,
    },
    /// Check whether a credential exists in Linux Secret Service for a provider.
    Status { provider: String },
    /// Remove a stored credential from Linux Secret Service.
    Delete { provider: String },
}

#[derive(Debug, Subcommand)]
enum ConfigAction {
    /// Print the COSMIC RON config directory path.
    Path,
    /// Initialize default COSMIC RON configuration files on disk.
    Init,
    /// Show the current effective configuration as pretty RON.
    Show,
    /// Validate RON syntax of all configuration files on disk.
    Validate,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliSessionStatus {
    Running,
    Blocked,
    Idle,
    Completed,
}

impl From<CliSessionStatus> for SessionStatus {
    fn from(value: CliSessionStatus) -> Self {
        match value {
            CliSessionStatus::Running => SessionStatus::Running,
            CliSessionStatus::Blocked => SessionStatus::Blocked,
            CliSessionStatus::Idle => SessionStatus::Idle,
            CliSessionStatus::Completed => SessionStatus::Completed,
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_target(false)
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Launch {
            agent,
            workdir,
            in_terminal,
            dry_run,
            extra_args,
        } => {
            commands::cmd_launch(agent, workdir, in_terminal, dry_run, extra_args).await?;
        }
        Commands::Prompt {
            text,
            agent,
            model,
            direct_api,
        } => {
            commands::cmd_prompt(text, agent, model, direct_api).await?;
        }
        Commands::Default { name } => {
            commands::cmd_default(name)?;
        }
        Commands::UsageSync { no_git, json } => {
            commands::cmd_usage_sync(no_git, json).await?;
        }
        Commands::Skills {
            action: SkillsAction::Sync { source },
        } => {
            commands::cmd_skills_sync(source)?;
        }
        Commands::WatchReport {
            session,
            agent,
            status,
            reason,
            workdir,
            tmux_pane,
        } => {
            commands::cmd_watch_report(session, agent, status.into(), reason, workdir, tmux_pane)
                .await?;
        }
        Commands::Discover { json } => {
            commands::cmd_discover(json).await?;
        }
        Commands::Sync { action } => match action {
            SyncAction::Init { remote } => commands::cmd_sync_init(remote).await?,
            SyncAction::Pull => commands::cmd_sync_pull().await?,
            SyncAction::Push { message } => commands::cmd_sync_push(message).await?,
            SyncAction::Status => commands::cmd_sync_status()?,
        },
        Commands::Secret { action } => match action {
            SecretAction::Set { provider, value } => commands::cmd_secret_set(provider, value).await?,
            SecretAction::Status { provider } => commands::cmd_secret_status(provider).await?,
            SecretAction::Delete { provider } => commands::cmd_secret_delete(provider).await?,
        },
        Commands::Config { action } => match action {
            ConfigAction::Path => commands::cmd_config_path()?,
            ConfigAction::Init => commands::cmd_config_init()?,
            ConfigAction::Show => commands::cmd_config_show()?,
            ConfigAction::Validate => commands::cmd_config_validate()?,
        },
    }

    Ok(())
}
