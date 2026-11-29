use cosmic::app::{Core, Task};
use cosmic::iced::futures::channel::mpsc as iced_mpsc;
use cosmic::iced::{Subscription, widget};
use cosmic::prelude::*;
use cosmic::widget::{Column, nav_bar};
use cosmic::{Element, executor};
use futures_util::SinkExt;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use space_tether_common::{
    APP_ID, ActiveSessionsSnapshot, ApprovalPolicy, AuthMode, CommandSpec, CosmicAccentPalette,
    CrashEvent, CrashHistory, DiscoveredModel, HardwareProfile, InteractionMode,
    ProviderPromptRequest, SecretStore, SpaceTetherConfig, ToolDetection, UsageSnapshot,
    WatchEvent, default_runner, ipc, launcher, paths, providers, registry, skills, theme_sync,
};
use std::path::PathBuf;
use tokio::sync::mpsc;

use crate::views;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    AgentsSetup,
    SkillsTheming,
    CrashWatch,
    Chat,
}

impl Page {
    pub fn from_cli_arg(arg: Option<&str>) -> Self {
        match arg.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("agents" | "setup" | "agents-setup") => Self::AgentsSetup,
            Some("skills" | "theming" | "skills-theming") => Self::SkillsTheming,
            Some("crash" | "watch" | "crash-watch") => Self::CrashWatch,
            Some("chat") => Self::Chat,
            _ => Self::Overview,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::AgentsSetup => "Agents & Setup",
            Self::SkillsTheming => "Skills & Theming",
            Self::CrashWatch => "Crash & Watch",
            Self::Chat => "Chat",
        }
    }

    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Overview => "view-grid-symbolic",
            Self::AgentsSetup => "preferences-system-symbolic",
            Self::SkillsTheming => "applications-graphics-symbolic",
            Self::CrashWatch => "dialog-warning-symbolic",
            Self::Chat => "mail-send-symbolic",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Flags {
    pub initial_page: Page,
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

pub struct SpaceTetherApp {
    pub core: Core,
    pub nav_model: nav_bar::Model,
    pub config: SpaceTetherConfig,
    pub usage: Option<UsageSnapshot>,
    pub hardware: HardwareProfile,
    pub tools: Vec<ToolDetection>,
    pub local_models: Vec<DiscoveredModel>,
    pub skills_list: Vec<skills::SkillInfo>,
    pub palette: CosmicAccentPalette,
    pub sessions: ActiveSessionsSnapshot,
    pub crashes: CrashHistory,

    // Form state
    pub agent_labels: Vec<String>,
    pub agent_ids: Vec<String>,
    pub terminal_input: String,
    pub fallback_dir_input: String,
    pub allowlist_input: String,
    pub secret_provider_idx: usize,
    pub secret_key_input: String,

    // Built-in Chat state
    pub chat_provider_idx: usize,
    pub chat_model_input: String,
    pub chat_prompt_input: String,
    pub chat_messages: Vec<ChatMessage>,
    pub chat_busy: bool,

    // Feedback banner
    pub status_banner: Option<String>,
    pub busy_task: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    LaunchDefaultAgent,
    RefreshUsage,
    RefreshLocalModels,
    LocalModelsLoaded(Vec<DiscoveredModel>),
    SelectDefaultAgent(usize),
    SelectInteractionMode(usize),
    TerminalInputChanged(String),
    FallbackDirChanged(String),
    SaveLaunchSettings,
    SelectDefaultGuardrail(usize),
    ToggleCoredumpAutoApprove(bool),
    AllowlistInputChanged(String),
    AddAllowlistedWorkspace,
    RemoveAllowlistedWorkspace(usize),
    InstallTool(usize),
    PullOllamaModel(String),
    SelectSecretProvider(usize),
    SecretKeyInputChanged(String),
    SaveSecretKey,
    SyncAllSkills,
    ToggleSkill(usize, bool),
    ToggleThemeSync(bool),
    SyncThemeNow,
    FocusSession(WatchEvent),
    DiagnoseCrash(CrashEvent),
    MuteApp(String),
    UnmuteApp(String),
    SelectChatProvider(usize),
    ChatModelInputChanged(String),
    ChatPromptInputChanged(String),
    SendChatPrompt,
    ChatReplyReceived(Result<String, String>),
    TaskCompleted(Result<String, String>),
    ExternalStateChanged,
}

impl SpaceTetherApp {
    pub fn active_page(&self) -> Page {
        self.nav_model
            .active_data::<Page>()
            .copied()
            .unwrap_or(Page::Overview)
    }

    fn rebuild_derived_fields(&mut self) {
        self.agent_ids = self.config.providers.iter().map(|p| p.id.clone()).collect();
        self.agent_labels = self
            .config
            .providers
            .iter()
            .map(|p| p.display_name.clone())
            .collect();
        self.terminal_input = format!(
            "{} {}",
            self.config.terminal.binary,
            self.config.terminal.exec_args.join(" ")
        )
        .trim()
        .to_string();
        self.fallback_dir_input = self.config.fallback_workdir.display().to_string();
    }

    fn reload_skills(&mut self) {
        if let Some(src) = skills::resolve_skills_source_dir(None, &self.config.sync_repo)
            && let Ok(targets) = skills::default_harness_skill_dirs()
            && let Ok(list) = skills::list_skills_status(&src, &targets)
        {
            self.skills_list = list;
        }
    }

    fn update_title(&mut self) -> Task<Message> {
        let title = format!("Space Tether — {}", self.active_page().title());
        self.set_header_title(title.clone());
        if let Some(id) = self.core.main_window_id() {
            self.set_window_title(title, id)
        } else {
            Task::none()
        }
    }
}

impl cosmic::Application for SpaceTetherApp {
    type Executor = executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Self::Flags) -> (Self, Task<Message>) {
        let mut nav_model = nav_bar::Model::default();
        let pages = [
            Page::Overview,
            Page::AgentsSetup,
            Page::SkillsTheming,
            Page::CrashWatch,
            Page::Chat,
        ];
        for (idx, page) in pages.into_iter().enumerate() {
            let entity = nav_model
                .insert()
                .text(page.title())
                .icon(cosmic::widget::icon::from_name(page.icon_name()))
                .data(page)
                .id();
            if page == flags.initial_page || (idx == 0 && flags.initial_page == Page::Overview) {
                nav_model.activate(entity);
            }
        }

        let config = SpaceTetherConfig::load_or_default().unwrap_or_default();
        let usage = UsageSnapshot::load_default().ok().flatten();
        let hardware = HardwareProfile::detect();
        let tools = registry::detect_all_tools();
        let local_models = providers::load_models_cache().unwrap_or_default();
        let palette = theme_sync::read_cosmic_palette();
        let sessions = ActiveSessionsSnapshot::load_default().unwrap_or_default();
        let crashes = CrashHistory::load_default().unwrap_or_default();

        let default_chat_idx = config
            .providers
            .iter()
            .position(|p| p.id == "ollama")
            .unwrap_or(0);
        let default_chat_model = config
            .providers
            .get(default_chat_idx)
            .and_then(|p| p.default_model.clone())
            .unwrap_or_else(|| "qwen3.5:4b".to_string());

        let mut app = Self {
            core,
            nav_model,
            config,
            usage,
            hardware,
            tools,
            local_models,
            skills_list: Vec::new(),
            palette,
            sessions,
            crashes,
            agent_labels: Vec::new(),
            agent_ids: Vec::new(),
            terminal_input: String::new(),
            fallback_dir_input: String::new(),
            allowlist_input: String::new(),
            secret_provider_idx: 2, // Gemini by default
            secret_key_input: String::new(),
            chat_provider_idx: default_chat_idx,
            chat_model_input: default_chat_model,
            chat_prompt_input: String::new(),
            chat_messages: Vec::new(),
            chat_busy: false,
            status_banner: None,
            busy_task: false,
        };
        app.rebuild_derived_fields();
        app.reload_skills();

        let title_task = app.update_title();
        let discover_task = cosmic::Task::perform(
            async { providers::discover_local_models(&[]).await },
            |models| cosmic::Action::App(Message::LocalModelsLoaded(models)),
        );

        (app, Task::batch([title_task, discover_task]))
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        Some(&self.nav_model)
    }

    fn on_nav_select(&mut self, id: nav_bar::Id) -> Task<Message> {
        self.nav_model.activate(id);
        self.update_title()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::run(watch_runtime_state_stream)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::LaunchDefaultAgent => {
                let cfg = self.config.clone();
                return cosmic::Task::perform(
                    async move {
                        let runner = default_runner();
                        launcher::spawn_agent_in_terminal(&cfg, None, None, &[], runner.as_ref())
                            .await
                            .map(|_| format!("Launched {}", cfg.default_agent))
                            .map_err(|e| e.to_string())
                    },
                    |res| cosmic::Action::App(Message::TaskCompleted(res)),
                );
            }
            Message::RefreshUsage => {
                self.busy_task = true;
                self.status_banner = Some("Running tether usage-sync...".to_string());
                return cosmic::Task::perform(
                    async {
                        let runner = default_runner();
                        let out = runner
                            .output(&CommandSpec::new("tether").arg("usage-sync"))
                            .await
                            .map_err(|e| e.to_string())?;
                        if out.success() {
                            Ok("Usage metrics synchronized".to_string())
                        } else {
                            Err(out.stderr.trim().to_string())
                        }
                    },
                    |res| cosmic::Action::App(Message::TaskCompleted(res)),
                );
            }
            Message::RefreshLocalModels => {
                return cosmic::Task::perform(
                    async { providers::discover_local_models(&[]).await },
                    |models| cosmic::Action::App(Message::LocalModelsLoaded(models)),
                );
            }
            Message::LocalModelsLoaded(models) => {
                if !models.is_empty() {
                    let _ = providers::save_models_cache(&models);
                }
                self.local_models = models;
            }
            Message::SelectDefaultAgent(idx) => {
                if let Some(id) = self.agent_ids.get(idx).cloned() {
                    self.config.default_agent = id.clone();
                    match self.config.save() {
                        Ok(()) => {
                            self.status_banner = Some(format!("Default agent updated to '{id}'"))
                        }
                        Err(e) => self.status_banner = Some(format!("Save error: {e}")),
                    }
                }
            }
            Message::SelectInteractionMode(idx) => {
                self.config.interaction_mode = if idx == 0 {
                    InteractionMode::TerminalTui
                } else {
                    InteractionMode::BuiltInChat
                };
                let _ = self.config.save();
            }
            Message::TerminalInputChanged(val) => {
                self.terminal_input = val;
            }
            Message::FallbackDirChanged(val) => {
                self.fallback_dir_input = val;
            }
            Message::SaveLaunchSettings => {
                let mut parts = self.terminal_input.split_whitespace();
                if let Some(bin) = parts.next() {
                    self.config.terminal.binary = bin.to_string();
                    self.config.terminal.exec_args = parts.map(ToString::to_string).collect();
                }
                if !self.fallback_dir_input.trim().is_empty() {
                    self.config.fallback_workdir = PathBuf::from(self.fallback_dir_input.trim());
                }
                match self.config.save() {
                    Ok(()) => self.status_banner = Some("Saved launch settings to RON config".to_string()),
                    Err(e) => self.status_banner = Some(format!("Failed to save config: {e}")),
                }
            }
            Message::SelectDefaultGuardrail(idx) => {
                self.config.guardrails.default_policy = match idx {
                    1 => ApprovalPolicy::AllowlistedWorkspacesOnly,
                    2 => ApprovalPolicy::AutoApproveAll,
                    _ => ApprovalPolicy::AskEveryTime,
                };
                let _ = self.config.save();
                self.status_banner = Some("Updated default guardrail policy".to_string());
            }
            Message::ToggleCoredumpAutoApprove(enabled) => {
                self.config.guardrails.automated_trigger_safeguards.coredump_diagnosis =
                    if enabled {
                        ApprovalPolicy::AutoApproveAll
                    } else {
                        ApprovalPolicy::AskEveryTime
                    };
                let _ = self.config.save();
            }
            Message::AllowlistInputChanged(val) => {
                self.allowlist_input = val;
            }
            Message::AddAllowlistedWorkspace => {
                let trimmed = self.allowlist_input.trim();
                if !trimmed.is_empty() {
                    self.config
                        .guardrails
                        .allowlisted_workspaces
                        .push(PathBuf::from(trimmed));
                    self.allowlist_input.clear();
                    let _ = self.config.save();
                }
            }
            Message::RemoveAllowlistedWorkspace(idx) => {
                if idx < self.config.guardrails.allowlisted_workspaces.len() {
                    self.config.guardrails.allowlisted_workspaces.remove(idx);
                    let _ = self.config.save();
                }
            }
            Message::InstallTool(idx) => {
                if let Some(tool) = self.tools.get(idx).map(|t| t.descriptor.clone()) {
                    self.busy_task = true;
                    self.status_banner = Some(format!("Installing {}...", tool.display_name));
                    return cosmic::Task::perform(
                        async move {
                            let runner = default_runner();
                            launcher::install_tool(&tool, runner.as_ref())
                                .await
                                .map_err(|e| e.to_string())
                        },
                        |res| cosmic::Action::App(Message::TaskCompleted(res)),
                    );
                }
            }
            Message::PullOllamaModel(model_id) => {
                self.busy_task = true;
                self.status_banner = Some(format!("Pulling Ollama model '{model_id}'..."));
                return cosmic::Task::perform(
                    async move {
                        let runner = default_runner();
                        let out = runner
                            .output(&CommandSpec::new("ollama").args(["pull", &model_id]))
                            .await
                            .map_err(|e| e.to_string())?;
                        if out.success() {
                            Ok(format!("Pulled Ollama model '{model_id}'"))
                        } else {
                            Err(out.stderr.trim().to_string())
                        }
                    },
                    |res| cosmic::Action::App(Message::TaskCompleted(res)),
                );
            }
            Message::SelectSecretProvider(idx) => {
                self.secret_provider_idx = idx;
            }
            Message::SecretKeyInputChanged(val) => {
                self.secret_key_input = val;
            }
            Message::SaveSecretKey => {
                let key = self.secret_key_input.trim().to_string();
                let provider_id = self
                    .agent_ids
                    .get(self.secret_provider_idx)
                    .cloned()
                    .unwrap_or_else(|| "gemini".to_string());
                if key.is_empty() {
                    self.status_banner = Some("Enter an API key first".to_string());
                    return Task::none();
                }
                self.secret_key_input.clear();
                return cosmic::Task::perform(
                    async move {
                        let store = SecretStore::connect().await.map_err(|e| e.to_string())?;
                        store
                            .set_secret(&provider_id, &key)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(format!(
                            "Stored API key for '{provider_id}' in Linux Secret Service"
                        ))
                    },
                    |res| cosmic::Action::App(Message::TaskCompleted(res)),
                );
            }
            Message::SyncAllSkills => {
                if let Some(src) = skills::resolve_skills_source_dir(None, &self.config.sync_repo)
                    && let Ok(targets) = skills::default_harness_skill_dirs()
                {
                    match skills::sync_skills_to_targets(&src, &targets) {
                        Ok(report) => {
                            self.status_banner = Some(format!(
                                "Synced {} skill(s) across harnesses",
                                report.skills_found.len()
                            ));
                            self.reload_skills();
                        }
                        Err(e) => self.status_banner = Some(format!("Skill sync error: {e}")),
                    }
                } else {
                    self.status_banner = Some("Skills source directory not found".to_string());
                }
            }
            Message::ToggleSkill(idx, enabled) => {
                if let Some(skill) = self.skills_list.get(idx).cloned()
                    && let Ok(targets) = skills::default_harness_skill_dirs()
                {
                    match skills::set_skill_enabled(&skill.source_path, &targets, enabled) {
                        Ok(()) => {
                            self.status_banner = Some(format!(
                                "{} skill '{}'",
                                if enabled { "Enabled" } else { "Disabled" },
                                skill.name
                            ));
                            self.reload_skills();
                        }
                        Err(e) => self.status_banner = Some(format!("Toggle error: {e}")),
                    }
                }
            }
            Message::ToggleThemeSync(enabled) => {
                self.config.theme_sync_enabled = enabled;
                let _ = self.config.save();
                if enabled
                    && let Ok((palette, _)) = theme_sync::sync_cosmic_theme_to_tuis()
                {
                    self.palette = palette;
                    self.status_banner =
                        Some("Synced COSMIC accent color to TUI themes".to_string());
                }
            }
            Message::SyncThemeNow => match theme_sync::sync_cosmic_theme_to_tuis() {
                Ok((palette, files)) => {
                    self.palette = palette;
                    self.status_banner = Some(format!(
                        "Regenerated {} TUI theme file(s) with accent {}",
                        files.len(),
                        self.palette.accent_hex
                    ));
                }
                Err(e) => self.status_banner = Some(format!("Theme sync error: {e}")),
            },
            Message::FocusSession(event) => {
                return cosmic::Task::perform(
                    async move {
                        let runner = default_runner();
                        ipc::focus_agent_session(&event, runner.as_ref())
                            .await
                            .map_err(|e| e.to_string())
                    },
                    |res| cosmic::Action::App(Message::TaskCompleted(res)),
                );
            }
            Message::DiagnoseCrash(crash) => {
                let cfg = self.config.clone();
                return cosmic::Task::perform(
                    async move {
                        let runner = default_runner();
                        launcher::spawn_crash_diagnosis(&cfg, &crash, runner.as_ref())
                            .await
                            .map(|_| format!("Opened crash diagnosis for {} (PID {})", crash.executable, crash.pid))
                            .map_err(|e| e.to_string())
                    },
                    |res| cosmic::Action::App(Message::TaskCompleted(res)),
                );
            }
            Message::MuteApp(app_name) => {
                if !self.config.muted_apps.contains(&app_name) {
                    self.config.muted_apps.push(app_name.clone());
                    let _ = self.config.save();
                    self.status_banner = Some(format!("Muted crash alerts for '{app_name}'"));
                }
            }
            Message::UnmuteApp(app_name) => {
                self.config.muted_apps.retain(|a| a != &app_name);
                let _ = self.config.save();
                self.status_banner = Some(format!("Unmuted '{app_name}'"));
            }
            Message::SelectChatProvider(idx) => {
                self.chat_provider_idx = idx;
                if let Some(prov) = self.config.providers.get(idx)
                    && let Some(model) = &prov.default_model
                {
                    self.chat_model_input = model.clone();
                }
            }
            Message::ChatModelInputChanged(val) => {
                self.chat_model_input = val;
            }
            Message::ChatPromptInputChanged(val) => {
                self.chat_prompt_input = val;
            }
            Message::SendChatPrompt => {
                let prompt = self.chat_prompt_input.trim().to_string();
                if prompt.is_empty() || self.chat_busy {
                    return Task::none();
                }
                let Some(provider) = self.config.providers.get(self.chat_provider_idx).cloned() else {
                    return Task::none();
                };
                let model = self.chat_model_input.trim().to_string();
                if model.is_empty() {
                    self.status_banner = Some("Specify a model ID before chatting".to_string());
                    return Task::none();
                }

                self.chat_messages.push(ChatMessage {
                    role: "You".to_string(),
                    content: prompt.clone(),
                });
                self.chat_prompt_input.clear();
                self.chat_busy = true;

                return cosmic::Task::perform(
                    async move {
                        let api_key = if provider.auth_mode == AuthMode::None {
                            None
                        } else if let Ok(store) = SecretStore::connect().await {
                            store.get_secret(&provider.id).await.ok().flatten()
                        } else {
                            None
                        };
                        providers::run_provider_prompt(
                            &provider,
                            &ProviderPromptRequest {
                                prompt,
                                model,
                                api_key,
                            },
                        )
                        .await
                        .map_err(|e| e.to_string())
                    },
                    |res| cosmic::Action::App(Message::ChatReplyReceived(res)),
                );
            }
            Message::ChatReplyReceived(result) => {
                self.chat_busy = false;
                match result {
                    Ok(reply) => self.chat_messages.push(ChatMessage {
                        role: "Assistant".to_string(),
                        content: reply,
                    }),
                    Err(err) => self.chat_messages.push(ChatMessage {
                        role: "Error".to_string(),
                        content: err,
                    }),
                }
            }
            Message::TaskCompleted(result) => {
                self.busy_task = false;
                self.tools = registry::detect_all_tools();
                self.usage = UsageSnapshot::load_default().ok().flatten();
                self.status_banner = Some(match result {
                    Ok(msg) => msg,
                    Err(err) => format!("Error: {err}"),
                });
            }
            Message::ExternalStateChanged => {
                self.usage = UsageSnapshot::load_default().ok().flatten();
                self.sessions = ActiveSessionsSnapshot::load_default().unwrap_or_default();
                self.crashes = CrashHistory::load_default().unwrap_or_default();
                self.palette = theme_sync::read_cosmic_palette();
                if let Ok(cfg) = SpaceTetherConfig::load_or_default() {
                    self.config = cfg;
                    self.rebuild_derived_fields();
                }
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let page_view = match self.active_page() {
            Page::Overview => views::view_overview(self),
            Page::AgentsSetup => views::view_agents_setup(self),
            Page::SkillsTheming => views::view_skills_theming(self),
            Page::CrashWatch => views::view_crash_watch(self),
            Page::Chat => views::view_chat(self),
        };

        let mut layout = Column::new().spacing(12).padding(20);
        if let Some(banner) = &self.status_banner {
            layout = layout.push(
                cosmic::widget::container(cosmic::widget::text::caption(banner))
                    .padding([6, 12])
                    .class(cosmic::theme::Container::Card),
            );
        }
        layout = layout.push(page_view);

        widget::scrollable(layout).into()
    }
}

fn watch_runtime_state_stream() -> impl futures_util::Stream<Item = Message> {
    cosmic::iced::stream::channel(16, |mut output: iced_mpsc::Sender<Message>| async move {
        let (tx, mut rx) = mpsc::channel::<()>(16);
        let watcher_res = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if res.is_ok() {
                let _ = tx.try_send(());
            }
        });
        let Ok(mut watcher): Result<RecommendedWatcher, _> = watcher_res else {
            futures_util::future::pending::<()>().await;
            return;
        };

        for dir in [paths::cache_dir().ok(), paths::cosmic_config_dir().ok()]
            .into_iter()
            .flatten()
        {
            let _ = std::fs::create_dir_all(&dir);
            let _ = watcher.watch(&dir, RecursiveMode::NonRecursive);
        }

        while rx.recv().await.is_some() {
            let _ = output.send(Message::ExternalStateChanged).await;
        }
    })
}
