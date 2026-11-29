use cosmic::Element;
use cosmic::iced::widget::progress_bar;
use cosmic::iced::{Alignment, Background, Border, Color, Length};
use cosmic::widget::{
    Column, Row, button, container, divider, dropdown, settings, space, text, text_input, toggler,
};
use space_tether_common::{ApprovalPolicy, InteractionMode, RecommendationTier, SessionStatus};

use crate::app::{Message, SpaceTetherApp};

fn column<'a>() -> Column<'a, Message, cosmic::Theme, cosmic::Renderer> {
    Column::new()
}

fn row<'a>() -> Row<'a, Message, cosmic::Theme, cosmic::Renderer> {
    Row::new()
}

pub fn view_overview(app: &SpaceTetherApp) -> Element<'_, Message> {
    let header = row()
        .align_y(Alignment::Center)
        .spacing(10)
        .push(text::title2("Overview").width(Length::Fill))
        .push(button::standard("Sync Usage").on_press(Message::RefreshUsage))
        .push(button::suggested("Launch Default Agent").on_press(Message::LaunchDefaultAgent));

    let mut cards_row = row().spacing(14);
    if let Some(snap) = &app.usage
        && !snap.providers.is_empty()
    {
        for prov in snap.providers.iter().take(3) {
            let s5_lim = prov.session_5h_limit.unwrap_or(100_000).max(1);
            let s5_pct = ((prov.session_5h_tokens as f32 / s5_lim as f32) * 100.0).clamp(0.0, 100.0);
            let wk_lim = prov.weekly_limit.unwrap_or(500_000).max(1);
            let wk_pct = ((prov.weekly_tokens as f32 / wk_lim as f32) * 100.0).clamp(0.0, 100.0);

            let card = container(
                column()
                    .spacing(10)
                    .push(
                        row()
                            .align_y(Alignment::Center)
                            .push(
                                column()
                                    .push(text::caption("Provider Quota"))
                                    .push(text::title4(&prov.display_name))
                                    .width(Length::Fill),
                            )
                            .push(text::caption(if prov.active { "Active" } else { "Idle" })),
                    )
                    .push(
                        column()
                            .spacing(4)
                            .push(
                                row()
                                    .push(text::body("5-Hour Session").width(Length::Fill))
                                    .push(text::caption(format!("{} tok", prov.session_5h_tokens))),
                            )
                            .push(progress_bar(0.0..=100.0, s5_pct).girth(8.0)),
                    )
                    .push(
                        column()
                            .spacing(4)
                            .push(
                                row()
                                    .push(text::body("Weekly Limit").width(Length::Fill))
                                    .push(text::caption(format!("{} tok", prov.weekly_tokens))),
                            )
                            .push(progress_bar(0.0..=100.0, wk_pct).girth(8.0)),
                    ),
            )
            .padding(16)
            .width(Length::Fill)
            .class(cosmic::theme::Container::Card);

            cards_row = cards_row.push(card);
        }
    } else {
        cards_row = cards_row.push(
            container(
                column()
                    .spacing(6)
                    .push(text::title4("No usage metrics synced yet"))
                    .push(text::body(
                        "Click 'Sync Usage' or enable the 15-minute systemd user timer (`space-tether-usage.timer`).",
                    )),
            )
            .padding(16)
            .width(Length::Fill)
            .class(cosmic::theme::Container::Card),
        );
    }

    // Daily Token Burn bar chart (full-width)
    let burn_section = build_daily_burn_card(app);

    column()
        .spacing(16)
        .push(header)
        .push(cards_row)
        .push(burn_section)
        .into()
}

fn build_daily_burn_card(app: &SpaceTetherApp) -> Element<'_, Message> {
    let mut bars = row()
        .spacing(16)
        .align_y(Alignment::End)
        .height(Length::Fixed(160.0));

    let days = app
        .usage
        .as_ref()
        .map(|u| u.daily_burn.as_slice())
        .unwrap_or(&[]);

    if days.is_empty() {
        bars = bars.push(
            container(text::caption("No 7-day token burn history recorded yet."))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        );
    } else {
        let max_tokens = days
            .iter()
            .map(|d| d.total_tokens)
            .max()
            .unwrap_or(1)
            .max(1);
        let accent = app.palette.accent_rgb;
        let bar_color = Color::from_rgb8(accent[0], accent[1], accent[2]);

        for day in days.iter().rev().take(7).rev() {
            let h = ((day.total_tokens as f32 / max_tokens as f32) * 110.0).max(8.0);
            let bar = container(space::Space::new().width(Length::Fixed(32.0)).height(Length::Fixed(h)))
                .style(move |_| container::Style {
                    background: Some(Background::Color(bar_color)),
                    border: Border {
                        radius: 6.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });

            bars = bars.push(
                column()
                    .spacing(6)
                    .align_x(Alignment::Center)
                    .width(Length::Fill)
                    .push(text::caption(format!("{}", day.total_tokens)))
                    .push(bar)
                    .push(text::caption(day.date.format("%a").to_string())),
            );
        }
    }

    container(
        column()
            .spacing(12)
            .push(text::title4("Daily Token Burn"))
            .push(bars),
    )
    .padding(16)
    .width(Length::Fill)
    .class(cosmic::theme::Container::Card)
    .into()
}

static INTERACTION_MODES: [&str; 2] = ["Terminal TUI", "Built-In Desktop Chat"];
static GUARDRAIL_POLICIES: [&str; 3] = [
    "Ask Every Time",
    "Allowlisted Workspaces Only",
    "Auto-Approve All",
];

pub fn view_agents_setup(app: &SpaceTetherApp) -> Element<'_, Message> {
    let selected_agent = app
        .agent_ids
        .iter()
        .position(|id| id == &app.config.default_agent);

    let selected_mode = match app.config.interaction_mode {
        InteractionMode::TerminalTui => Some(0),
        InteractionMode::BuiltInChat => Some(1),
    };

    let launch_section = settings::section()
        .title("Launch Configuration")
        .add(settings::item(
            "Default Agent",
            dropdown(
                &app.agent_labels,
                selected_agent,
                Message::SelectDefaultAgent,
            ),
        ))
        .add(settings::item(
            "Interaction Mode",
            dropdown(
                &INTERACTION_MODES,
                selected_mode,
                Message::SelectInteractionMode,
            ),
        ))
        .add(settings::item(
            "Terminal Command",
            text_input("cosmic-term -e", &app.terminal_input)
                .on_input(Message::TerminalInputChanged)
                .width(Length::Fixed(280.0)),
        ))
        .add(settings::item(
            "Fallback Directory",
            text_input("~/Work", &app.fallback_dir_input)
                .on_input(Message::FallbackDirChanged)
                .width(Length::Fixed(280.0)),
        ))
        .add(settings::item(
            "Apply Launch Settings",
            button::suggested("Save").on_press(Message::SaveLaunchSettings),
        ));

    let selected_policy = match app.config.guardrails.default_policy {
        ApprovalPolicy::AskEveryTime => Some(0),
        ApprovalPolicy::AllowlistedWorkspacesOnly => Some(1),
        ApprovalPolicy::AutoApproveAll => Some(2),
    };
    let coredump_auto = app
        .config
        .guardrails
        .automated_trigger_safeguards
        .coredump_diagnosis
        == ApprovalPolicy::AutoApproveAll;

    let mut guardrail_section = settings::section()
        .title("Auto-Approve Guardrails")
        .add(settings::item(
            "Default Approval Policy",
            dropdown(&GUARDRAIL_POLICIES, selected_policy, Message::SelectDefaultGuardrail),
        ))
        .add(settings::item(
            "Allow Auto-Approve on Coredump Diagnosis (Not Recommended)",
            toggler(coredump_auto).on_toggle(Message::ToggleCoredumpAutoApprove),
        ))
        .add(settings::item(
            "Add Allowlisted Workspace",
            row()
                .spacing(8)
                .push(
                    text_input("/home/user/Work/sandbox", &app.allowlist_input)
                        .on_input(Message::AllowlistInputChanged)
                        .width(Length::Fixed(240.0)),
                )
                .push(button::standard("Add").on_press(Message::AddAllowlistedWorkspace)),
        ));

    for (idx, path) in app
        .config
        .guardrails
        .allowlisted_workspaces
        .iter()
        .enumerate()
    {
        guardrail_section = guardrail_section.add(settings::item(
            path.display().to_string(),
            button::destructive("Remove").on_press(Message::RemoveAllowlistedWorkspace(idx)),
        ));
    }

    // Provider CLIs & Tool Registry
    let mut tools_section = settings::section().title("Provider CLIs & Local Tools (mise / Flatpak)");
    for (idx, tool) in app.tools.iter().enumerate() {
        let control: Element<'_, Message> = if tool.installed {
            text::caption(format!(
                "Installed ({})",
                tool.detected_via.as_deref().unwrap_or("PATH")
            ))
            .into()
        } else {
            button::suggested("Install")
                .on_press(Message::InstallTool(idx))
                .into()
        };
        tools_section = tools_section.add(settings::item(tool.descriptor.display_name.clone(), control));
    }

    // Hardware-aware defaults & API keys
    let hw_summary = format!(
        "{} MiB RAM total ({} MiB available){}",
        app.hardware.total_ram_mib,
        app.hardware.available_ram_mib,
        if app.hardware.constrained_cpu_laptop {
            " — targeting Q4_K_M CPU models under 3.5 GB"
        } else {
            ""
        }
    );
    let mut recs_section = settings::section()
        .title("Hardware-Aware Model Defaults & Local Models")
        .add(settings::item(
            hw_summary,
            button::standard("Refresh Local Models").on_press(Message::RefreshLocalModels),
        ));

    for rec in app.hardware.recommended_defaults() {
        let right: Element<'_, Message> = match (rec.tier, rec.pull_id) {
            (RecommendationTier::LocalCpuOnly, Some(pull_id)) => {
                button::standard("ollama pull")
                    .on_press(Message::PullOllamaModel(pull_id))
                    .into()
            }
            _ => text::caption("Free Cloud Tier").into(),
        };
        recs_section = recs_section.add(settings::item::builder(rec.model_name).description(rec.rationale).control(right));
    }

    let secret_section = settings::section()
        .title("Provider Credentials (Linux Secret Service via oo7)")
        .add(settings::item(
            "Provider",
            dropdown(
                &app.agent_labels,
                Some(app.secret_provider_idx),
                Message::SelectSecretProvider,
            ),
        ))
        .add(settings::item(
            "API Key / Token",
            row()
                .spacing(8)
                .push(
                    text_input("Paste API key (stored in Keyring, never RON)", &app.secret_key_input)
                        .password()
                        .on_input(Message::SecretKeyInputChanged)
                        .width(Length::Fixed(260.0)),
                )
                .push(button::suggested("Store in Keyring").on_press(Message::SaveSecretKey)),
        ));

    column()
        .spacing(16)
        .push(text::title2("Agents & Setup"))
        .push(launch_section)
        .push(guardrail_section)
        .push(tools_section)
        .push(recs_section)
        .push(secret_section)
        .into()
}

pub fn view_skills_theming(app: &SpaceTetherApp) -> Element<'_, Message> {
    let header = row()
        .align_y(Alignment::Center)
        .push(text::title2("Skills & Theming").width(Length::Fill))
        .push(button::suggested("Sync All Symlinks").on_press(Message::SyncAllSkills));

    let mut skills_section = settings::section().title("Shared Agent Skills");
    if app.skills_list.is_empty() {
        skills_section = skills_section.add(settings::item(
            "No portable skills found",
            text::caption("Run `just install` or open from the space-tether workspace."),
        ));
    } else {
        for (idx, skill) in app.skills_list.iter().enumerate() {
            let harnesses = if skill.linked_harnesses.is_empty() {
                "Not linked".to_string()
            } else {
                skill
                    .linked_harnesses
                    .iter()
                    .map(|h| format!("[{h}]"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            skills_section = skills_section.add(
                settings::item::builder(format!("{}  {}", skill.name, harnesses))
                    .description(&skill.description)
                    .control(
                        toggler(skill.enabled)
                            .on_toggle(move |v| Message::ToggleSkill(idx, v)),
                    ),
            );
        }
    }

    let accent = app.palette.accent_rgb;
    let swatch_color = Color::from_rgb8(accent[0], accent[1], accent[2]);
    let swatch = container(space::Space::new().width(Length::Fixed(28.0)).height(Length::Fixed(28.0)))
        .style(move |_| container::Style {
            background: Some(Background::Color(swatch_color)),
            border: Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });

    let theme_section = settings::section()
        .title("COSMIC-to-TUI Theme Sync")
        .add(settings::item(
            "Sync COSMIC accent color to agent TUIs",
            toggler(app.config.theme_sync_enabled).on_toggle(Message::ToggleThemeSync),
        ))
        .add(settings::item(
            format!(
                "Active Palette ({}, Accent {})",
                if app.palette.is_dark { "Dark" } else { "Light" },
                app.palette.accent_hex
            ),
            row()
                .spacing(10)
                .align_y(Alignment::Center)
                .push(swatch)
                .push(button::standard("Sync Theme Now").on_press(Message::SyncThemeNow)),
        ));

    column()
        .spacing(16)
        .push(header)
        .push(skills_section)
        .push(theme_section)
        .into()
}

pub fn view_crash_watch(app: &SpaceTetherApp) -> Element<'_, Message> {
    let header = row()
        .align_y(Alignment::Center)
        .push(text::title2("Crash & Watch").width(Length::Fill))
        .push(button::suggested("Launch Default Agent").on_press(Message::LaunchDefaultAgent));

    let mut sessions_section = settings::section().title("Active Agent Sessions");
    if app.sessions.sessions.is_empty() {
        sessions_section = sessions_section.add(settings::item(
            "No active or blocked agent sessions reported",
            text::caption("Sessions update automatically via $XDG_RUNTIME_DIR/space-tether-watch.sock"),
        ));
    } else {
        for event in app.sessions.sessions.values() {
            let status_label = match event.status {
                SessionStatus::Blocked => format!(
                    "Blocked: {}",
                    event.reason.as_deref().unwrap_or("Awaiting approval")
                ),
                SessionStatus::Running => "Running".to_string(),
                SessionStatus::Idle => "Idle".to_string(),
                SessionStatus::Completed => "Completed".to_string(),
            };
            let title = format!(
                "{} — {}",
                event.agent,
                event
                    .workdir
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| event.session_id.clone())
            );
            sessions_section = sessions_section.add(
                settings::item::builder(title)
                    .description(status_label)
                    .control(button::standard("Focus").on_press(Message::FocusSession(event.clone()))),
            );
        }
    }

    let mut crashes_section = settings::section().title("Recent Coredumps (systemd-coredump)");
    if app.crashes.events.is_empty() {
        crashes_section = crashes_section.add(settings::item(
            "No recent coredumps recorded",
            text::caption("Enable `space-tether-crash.service` to monitor systemd-coredump events."),
        ));
    } else {
        for crash in app.crashes.events.iter().take(15) {
            let title = format!("{} ({}) — PID {}", crash.executable, crash.signal, crash.pid);
            let ts = crash.timestamp.format("%Y-%m-%d %H:%M UTC").to_string();
            crashes_section = crashes_section.add(
                settings::item::builder(title)
                    .description(ts)
                    .control(
                        row()
                            .spacing(8)
                            .push(
                                button::suggested("Diagnose")
                                    .on_press(Message::DiagnoseCrash(crash.clone())),
                            )
                            .push(
                                button::standard("Mute")
                                    .on_press(Message::MuteApp(crash.executable.clone())),
                            ),
                    ),
            );
        }
    }

    let mut muted_row = row().spacing(8).align_y(Alignment::Center);
    if app.config.muted_apps.is_empty() {
        muted_row = muted_row.push(text::caption("None"));
    } else {
        for muted in &app.config.muted_apps {
            muted_row = muted_row.push(
                button::standard(format!("{muted} ×")).on_press(Message::UnmuteApp(muted.clone())),
            );
        }
    }

    let muted_section = settings::section()
        .title("Muted Apps")
        .add(settings::item("Ignored during crash notifications", muted_row));

    column()
        .spacing(16)
        .push(header)
        .push(sessions_section)
        .push(crashes_section)
        .push(muted_section)
        .into()
}

pub fn view_chat(app: &SpaceTetherApp) -> Element<'_, Message> {
    let controls = row()
        .spacing(10)
        .align_y(Alignment::Center)
        .push(text::title2("Chat").width(Length::Fill))
        .push(dropdown(
            &app.agent_labels,
            Some(app.chat_provider_idx),
            Message::SelectChatProvider,
        ))
        .push(
            text_input("Model ID (e.g. qwen3.5:4b, gemini-2.5-flash)", &app.chat_model_input)
                .on_input(Message::ChatModelInputChanged)
                .width(Length::Fixed(260.0)),
        );

    let mut transcript = column().spacing(10);
    if app.chat_messages.is_empty() {
        transcript = transcript.push(
            container(text::body(
                "Send a prompt directly through Space Tether's native Rust provider adapters (Ollama, LM Studio, Gemini, Anthropic, or OpenAI-compatible endpoints).",
            ))
            .padding(16)
            .width(Length::Fill)
            .class(cosmic::theme::Container::Card),
        );
    } else {
        for msg in &app.chat_messages {
            transcript = transcript.push(
                container(
                    column()
                        .spacing(4)
                        .push(text::caption(&msg.role))
                        .push(text::body(&msg.content)),
                )
                .padding(12)
                .width(Length::Fill)
                .class(cosmic::theme::Container::Card),
            );
        }
    }

    let mut send_btn = button::suggested(if app.chat_busy { "Thinking..." } else { "Send" });
    if !app.chat_busy {
        send_btn = send_btn.on_press(Message::SendChatPrompt);
    }

    let composer = row()
        .spacing(10)
        .align_y(Alignment::Center)
        .push(
            text_input("Ask your configured model...", &app.chat_prompt_input)
                .on_input(Message::ChatPromptInputChanged)
                .on_submit(|_| Message::SendChatPrompt)
                .width(Length::Fill),
        )
        .push(send_btn);

    column()
        .spacing(14)
        .push(controls)
        .push(divider::horizontal::default())
        .push(transcript)
        .push(composer)
        .into()
}
