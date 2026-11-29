use cosmic::Element;
use cosmic::app::{Core, Task};
use cosmic::iced::core::window;
use cosmic::iced::futures::channel::mpsc as iced_mpsc;
use cosmic::iced::widget::progress_bar;
use cosmic::iced::window::Id;
use cosmic::iced::{Alignment, Length, Rectangle, Subscription};
use cosmic::surface::action::{app_popup, destroy_popup};
use cosmic::widget::dropdown::popup_dropdown;
use cosmic::widget::{self, Column, Row, button, container, divider, mouse_area, text};
use futures_util::SinkExt;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use space_tether_common::{
    APP_ID, CommandSpec, SpaceTetherConfig, UsageSnapshot, default_runner, launcher, paths,
};
use std::path::PathBuf;
use tokio::sync::mpsc;

pub struct SpaceTetherApplet {
    core: Core,
    popup: Option<Id>,
    config: SpaceTetherConfig,
    usage: Option<UsageSnapshot>,
    agent_labels: Vec<String>,
    agent_ids: Vec<String>,
    syncing: bool,
    status_note: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Message {
    PopupClosed(Id),
    Surface(cosmic::surface::Action<Message>),
    SelectDefaultAgent(usize),
    LaunchDefaultAgent,
    BuildAppletAction,
    SyncNow,
    SyncCompleted(Result<(), String>),
    OpenConfigure,
    ConfigChanged,
    UsageFileChanged,
}

impl SpaceTetherApplet {
    fn rebuild_agent_lists(&mut self) {
        self.agent_ids = self.config.providers.iter().map(|p| p.id.clone()).collect();
        self.agent_labels = self
            .config
            .providers
            .iter()
            .map(|p| p.display_name.clone())
            .collect();
    }

    fn selected_agent_index(&self) -> Option<usize> {
        self.agent_ids
            .iter()
            .position(|id| id == &self.config.default_agent)
    }

    fn active_provider_metrics(&self) -> (String, f32, String, f32, String) {
        let active_id = &self.config.default_agent;
        let Some(snap) = &self.usage else {
            return (
                "No usage synced yet".to_string(),
                0.0,
                "0 tok".to_string(),
                0.0,
                "0 tok".to_string(),
            );
        };

        let prov = snap
            .providers
            .iter()
            .find(|p| &p.provider_id == active_id)
            .or_else(|| snap.providers.first());

        let Some(p) = prov else {
            return (
                "No provider usage data".to_string(),
                0.0,
                "0 tok".to_string(),
                0.0,
                "0 tok".to_string(),
            );
        };

        let s5_limit = p.session_5h_limit.unwrap_or(100_000).max(1);
        let s5_pct = ((p.session_5h_tokens as f32 / s5_limit as f32) * 100.0).clamp(0.0, 100.0);
        let s5_label = match p.session_5h_limit {
            Some(lim) => format!(
                "{} / {} ({:.0}%)",
                format_tokens(p.session_5h_tokens),
                format_tokens(lim),
                s5_pct
            ),
            None => format!("{} tok", format_tokens(p.session_5h_tokens)),
        };

        let wk_limit = p.weekly_limit.unwrap_or(500_000).max(1);
        let wk_pct = ((p.weekly_tokens as f32 / wk_limit as f32) * 100.0).clamp(0.0, 100.0);
        let wk_label = match p.weekly_limit {
            Some(lim) => format!(
                "{} / {} ({:.0}%)",
                format_tokens(p.weekly_tokens),
                format_tokens(lim),
                wk_pct
            ),
            None => format!("{} tok", format_tokens(p.weekly_tokens)),
        };

        (p.display_name.clone(), s5_pct, s5_label, wk_pct, wk_label)
    }

    fn popup_view(&self) -> Element<'_, cosmic::Action<Message>> {
        let (_prov_name, s5_pct, s5_label, wk_pct, wk_label) = self.active_provider_metrics();

        let dropdown = popup_dropdown(
            &self.agent_labels,
            self.selected_agent_index(),
            Message::SelectDefaultAgent,
            self.popup.unwrap_or(Id::NONE),
            Message::Surface,
            |m| m,
        );

        let session_bar = Column::new()
            .spacing(4)
            .push(
                Row::new()
                    .width(Length::Fill)
                    .push(text::body("5-Hour Session").width(Length::Fill))
                    .push(text::caption(s5_label)),
            )
            .push(progress_bar(0.0..=100.0, s5_pct).girth(8.0));

        let weekly_bar = Column::new()
            .spacing(4)
            .push(
                Row::new()
                    .width(Length::Fill)
                    .push(text::body("Weekly Limit").width(Length::Fill))
                    .push(text::caption(wk_label)),
            )
            .push(progress_bar(0.0..=100.0, wk_pct).girth(8.0));

        let sync_label = if self.syncing { "Syncing..." } else { "Sync Now" };
        let mut sync_btn = button::standard(sync_label);
        if !self.syncing {
            sync_btn = sync_btn.on_press(Message::SyncNow);
        }

        let actions = Row::new()
            .spacing(8)
            .align_y(Alignment::Center)
            .push(sync_btn)
            .push(button::standard("Build Applet").on_press(Message::BuildAppletAction))
            .push(button::suggested("Configure...").on_press(Message::OpenConfigure));

        let mut body = Column::new()
            .spacing(12)
            .padding(14)
            .width(Length::Fixed(340.0))
            .push(
                Row::new()
                    .align_y(Alignment::Center)
                    .push(text::title4("Agents").width(Length::Fill))
                    .push(
                        button::icon(widget::icon::from_name("utilities-terminal-symbolic"))
                            .tooltip("Launch default agent")
                            .on_press(Message::LaunchDefaultAgent),
                    ),
            )
            .push(dropdown)
            .push(divider::horizontal::default())
            .push(session_bar)
            .push(weekly_bar)
            .push(divider::horizontal::default())
            .push(actions);

        if let Some(note) = &self.status_note {
            body = body.push(text::caption(note));
        }

        Element::from(self.core.applet.popup_container(container(body))).map(cosmic::Action::App)
    }
}

impl cosmic::Application for SpaceTetherApplet {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: Self::Flags) -> (Self, Task<Message>) {
        let config = SpaceTetherConfig::load_or_default().unwrap_or_default();
        let usage = UsageSnapshot::load_default().ok().flatten();
        let mut app = Self {
            core,
            popup: None,
            config,
            usage,
            agent_labels: Vec::new(),
            agent_ids: Vec::new(),
            syncing: false,
            status_note: None,
        };
        app.rebuild_agent_lists();
        (app, Task::none())
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn subscription(&self) -> Subscription<Message> {
        let usage_watch = Subscription::run(watch_usage_file_stream);
        let config_watch = Subscription::run(watch_config_dir_stream);
        Subscription::batch([usage_watch, config_watch])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PopupClosed(id) => {
                if self.popup == Some(id) {
                    self.popup = None;
                }
            }
            Message::Surface(action) => {
                return cosmic::task::message(cosmic::Action::Surface(action));
            }
            Message::SelectDefaultAgent(idx) => {
                if let Some(id) = self.agent_ids.get(idx).cloned() {
                    self.config.default_agent = id.clone();
                    match self.config.save() {
                        Ok(()) => {
                            self.status_note = Some(format!("Default agent switched to {id}"));
                        }
                        Err(err) => {
                            self.status_note = Some(format!("Failed to save config: {err}"));
                        }
                    }
                }
            }
            Message::LaunchDefaultAgent => {
                let cfg = self.config.clone();
                return cosmic::Task::perform(
                    async move {
                        let runner = default_runner();
                        let _ = launcher::spawn_agent_in_terminal(
                            &cfg,
                            None,
                            None,
                            &[],
                            runner.as_ref(),
                        )
                        .await;
                    },
                    |_| cosmic::Action::App(Message::ConfigChanged),
                );
            }
            Message::BuildAppletAction => {
                let cfg = self.config.clone();
                let prompt = vec![
                    "Use the libcosmic-applet-dev skill to scaffold a new COSMIC panel applet."
                        .to_string(),
                ];
                return cosmic::Task::perform(
                    async move {
                        let runner = default_runner();
                        let _ = launcher::spawn_agent_in_terminal(
                            &cfg,
                            None,
                            None,
                            &prompt,
                            runner.as_ref(),
                        )
                        .await;
                    },
                    |_| cosmic::Action::App(Message::ConfigChanged),
                );
            }
            Message::SyncNow => {
                self.syncing = true;
                self.status_note = Some("Polling provider usage...".to_string());
                return cosmic::Task::perform(
                    async {
                        let runner = default_runner();
                        let out = runner
                            .output(&CommandSpec::new("tether").arg("usage-sync"))
                            .await
                            .map_err(|e| e.to_string())?;
                        if out.success() {
                            Ok(())
                        } else {
                            Err(out.stderr.trim().to_string())
                        }
                    },
                    |res| cosmic::Action::App(Message::SyncCompleted(res)),
                );
            }
            Message::SyncCompleted(result) => {
                self.syncing = false;
                self.usage = UsageSnapshot::load_default().ok().flatten();
                self.status_note = match result {
                    Ok(()) => Some("Usage snapshot updated".to_string()),
                    Err(e) => Some(format!("Sync failed: {e}")),
                };
            }
            Message::OpenConfigure => {
                let close_task = self
                    .popup
                    .take()
                    .map(|id| cosmic::task::message(cosmic::Action::Surface(destroy_popup(id))))
                    .unwrap_or_else(Task::none);
                let launch_task = cosmic::Task::perform(
                    async {
                        let runner = default_runner();
                        let _ = launcher::spawn_desktop_hub(Some("overview"), runner.as_ref()).await;
                    },
                    |_| cosmic::Action::App(Message::ConfigChanged),
                );
                return Task::batch([close_task, launch_task]);
            }
            Message::ConfigChanged => {
                if let Ok(cfg) = SpaceTetherConfig::load_or_default() {
                    self.config = cfg;
                    self.rebuild_agent_lists();
                }
            }
            Message::UsageFileChanged => {
                if let Ok(snap) = UsageSnapshot::load_default() {
                    self.usage = snap;
                }
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let have_popup = self.popup;
        let btn = self
            .core
            .applet
            .icon_button("utilities-terminal-symbolic")
            .on_press_with_rectangle(move |offset, bounds| {
                if let Some(id) = have_popup {
                    Message::Surface(destroy_popup(id))
                } else {
                    Message::Surface(app_popup::<SpaceTetherApplet>(
                        |_| Default::default(),
                        move |state: &mut SpaceTetherApplet| {
                            let new_id = Id::unique();
                            state.popup = Some(new_id);
                            let mut popup_settings = state.core.applet.get_popup_settings(
                                state.core.main_window_id().unwrap(),
                                new_id,
                                None,
                                None,
                                None,
                            );
                            popup_settings.positioner.anchor_rect = Rectangle {
                                x: (bounds.x - offset.x) as i32,
                                y: (bounds.y - offset.y) as i32,
                                width: bounds.width as i32,
                                height: bounds.height as i32,
                            };
                            popup_settings
                        },
                        Some(Box::new(|state: &SpaceTetherApplet| state.popup_view())),
                    ))
                }
            });

        // Middle-click spawns default agent directly in the configured terminal
        let clickable = mouse_area(btn).on_middle_press(Message::LaunchDefaultAgent);

        Element::from(self.core.applet.applet_tooltip::<Message>(
            clickable,
            format!(
                "Space Tether ({}) — Left-click: quota, Middle-click: launch",
                self.config.default_agent
            ),
            self.popup.is_some(),
            Message::Surface,
            None,
        ))
    }

    fn view_window(&self, _id: Id) -> Element<'_, Message> {
        text::body("Space Tether").into()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}k", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

fn watch_usage_file_stream() -> impl futures_util::Stream<Item = Message> {
    cosmic::iced::stream::channel(16, |mut output: iced_mpsc::Sender<Message>| async move {
        let Ok(cache_dir) = paths::cache_dir() else {
            futures_util::future::pending::<()>().await;
            return;
        };
        let _ = std::fs::create_dir_all(&cache_dir);
        watch_dir_loop(cache_dir, &mut output, || Message::UsageFileChanged).await;
    })
}

fn watch_config_dir_stream() -> impl futures_util::Stream<Item = Message> {
    cosmic::iced::stream::channel(16, |mut output: iced_mpsc::Sender<Message>| async move {
        let Ok(cfg_dir) = paths::cosmic_config_dir() else {
            futures_util::future::pending::<()>().await;
            return;
        };
        let _ = std::fs::create_dir_all(&cfg_dir);
        watch_dir_loop(cfg_dir, &mut output, || Message::ConfigChanged).await;
    })
}

async fn watch_dir_loop<F>(
    dir: PathBuf,
    output: &mut iced_mpsc::Sender<Message>,
    make_msg: F,
) where
    F: Fn() -> Message + Send + Sync + 'static,
{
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

    if watcher.watch(&dir, RecursiveMode::NonRecursive).is_err() {
        futures_util::future::pending::<()>().await;
        return;
    }

    while rx.recv().await.is_some() {
        let _ = output.send(make_msg()).await;
    }
}
