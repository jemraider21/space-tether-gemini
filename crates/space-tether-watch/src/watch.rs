use cosmic::Element;
use cosmic::app::{Core, Task};
use cosmic::iced::core::window;
use cosmic::iced::futures::channel::mpsc as iced_mpsc;
use cosmic::iced::window::Id;
use cosmic::iced::{Alignment, Background, Border, Color, Length, Rectangle, Subscription, time};
use cosmic::surface::action::{app_popup, destroy_popup};
use cosmic::widget::{self, Column, Row, button, container, divider, text};
use futures_util::SinkExt;
use space_tether_common::{
    ActiveSessionsSnapshot, SessionStatus, WatchEvent, default_runner, ipc, launcher, paths,
};
use std::collections::HashMap;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::UnixListener;
use zbus::zvariant::Value;
use zbus::{Connection, proxy};

const WATCH_APP_ID: &str = "io.github.jemraider21.SpaceTether.Watch";

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<&str>,
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;
}

pub struct SpaceTetherWatchApplet {
    core: Core,
    popup: Option<Id>,
    sessions: ActiveSessionsSnapshot,
    pulse_bright: bool,
    status_note: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Message {
    PopupClosed(Id),
    Surface(cosmic::surface::Action<Message>),
    SessionEventReceived(WatchEvent),
    PulseTick,
    FocusSession(WatchEvent),
    FocusCompleted(String),
    OpenCrashWatchHub,
}

impl SpaceTetherWatchApplet {
    fn blocked_sessions(&self) -> Vec<&WatchEvent> {
        self.sessions
            .sessions
            .values()
            .filter(|e| e.status == SessionStatus::Blocked)
            .collect()
    }

    fn popup_view(&self) -> Element<'_, cosmic::Action<Message>> {
        let blocked = self.blocked_sessions();
        let mut list = Column::new().spacing(10);

        if blocked.is_empty() && self.sessions.sessions.is_empty() {
            list = list.push(text::caption(
                "All clear — no background coding agents are currently waiting for approval.",
            ));
        } else {
            let items: Vec<&WatchEvent> = if !blocked.is_empty() {
                blocked
            } else {
                self.sessions.sessions.values().collect()
            };

            for ev in items {
                let reason = ev.reason.as_deref().unwrap_or(match ev.status {
                    SessionStatus::Blocked => "Awaiting approval / input",
                    SessionStatus::Running => "Running",
                    SessionStatus::Idle => "Idle",
                    SessionStatus::Completed => "Completed",
                });
                let item_row = Row::new()
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .push(
                        Column::new()
                            .spacing(2)
                            .width(Length::Fill)
                            .push(text::body(format!("{} — {}", ev.agent, reason)))
                            .push(text::caption(
                                ev.workdir
                                    .as_ref()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_else(|| ev.session_id.clone()),
                            )),
                    )
                    .push(
                        button::suggested("Focus").on_press(Message::FocusSession(ev.clone())),
                    );
                list = list.push(
                    container(item_row)
                        .padding(10)
                        .class(cosmic::theme::Container::Card),
                );
            }
        }

        let mut body = Column::new()
            .spacing(12)
            .padding(14)
            .width(Length::Fixed(360.0))
            .push(
                Row::new()
                    .align_y(Alignment::Center)
                    .push(text::title4("Blocked Sessions").width(Length::Fill))
                    .push(button::standard("Open Hub").on_press(Message::OpenCrashWatchHub)),
            )
            .push(divider::horizontal::default())
            .push(list);

        if let Some(note) = &self.status_note {
            body = body.push(text::caption(note));
        }

        Element::from(self.core.applet.popup_container(container(body))).map(cosmic::Action::App)
    }
}

impl cosmic::Application for SpaceTetherWatchApplet {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = WATCH_APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: Self::Flags) -> (Self, Task<Message>) {
        let sessions = ActiveSessionsSnapshot::load_default().unwrap_or_default();
        (
            Self {
                core,
                popup: None,
                sessions,
                pulse_bright: true,
                status_note: None,
            },
            Task::none(),
        )
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn subscription(&self) -> Subscription<Message> {
        let socket_sub = Subscription::run(unix_socket_watch_stream);
        if self.sessions.blocked_count() > 0 {
            let pulse = time::every(Duration::from_millis(900)).map(|_| Message::PulseTick);
            Subscription::batch([socket_sub, pulse])
        } else {
            socket_sub
        }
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
            Message::SessionEventReceived(event) => {
                self.sessions.upsert(event);
                let _ = self.sessions.save_atomic_default();
            }
            Message::PulseTick => {
                self.pulse_bright = !self.pulse_bright;
            }
            Message::FocusSession(event) => {
                return cosmic::Task::perform(
                    async move {
                        let runner = default_runner();
                        let summary = ipc::focus_agent_session(&event, runner.as_ref())
                            .await
                            .unwrap_or_else(|e| format!("Focus fallback: {e}"));
                        // Wayland compositor focus fallback notification when no tmux pane was raised
                        if !summary.contains("switched tmux pane") {
                            let _ = send_focus_fallback_notification(&event).await;
                        }
                        summary
                    },
                    |msg| cosmic::Action::App(Message::FocusCompleted(msg)),
                );
            }
            Message::FocusCompleted(msg) => {
                self.status_note = Some(msg);
            }
            Message::OpenCrashWatchHub => {
                let close_task = self
                    .popup
                    .take()
                    .map(|id| cosmic::task::message(cosmic::Action::Surface(destroy_popup(id))))
                    .unwrap_or_else(Task::none);
                let launch_task = cosmic::Task::perform(
                    async {
                        let runner = default_runner();
                        let _ = launcher::spawn_desktop_hub(Some("crash"), runner.as_ref()).await;
                    },
                    |_| cosmic::Action::App(Message::FocusCompleted("Opened Crash & Watch".into())),
                );
                return Task::batch([close_task, launch_task]);
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let blocked = self.sessions.blocked_count();
        let have_popup = self.popup;

        let badge_content: Element<'_, Message> = if blocked > 0 {
            let bg = if self.pulse_bright {
                Color::from_rgb8(0x00, 0xC4, 0xB4)
            } else {
                Color::from_rgb8(0x00, 0x7A, 0x72)
            };
            container(
                Row::new()
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .push(widget::icon::from_name("dialog-warning-symbolic").size(14))
                    .push(text::caption(blocked.to_string())),
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                background: Some(Background::Color(bg)),
                text_color: Some(Color::BLACK),
                border: Border {
                    radius: 999.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
        } else {
            // Dimmed icon when idle
            widget::icon::from_name("emblem-ok-symbolic")
                .size(16)
                .into()
        };

        let btn = self
            .core
            .applet
            .button_from_element(badge_content, true)
            .on_press_with_rectangle(move |offset, bounds| {
                if let Some(id) = have_popup {
                    Message::Surface(destroy_popup(id))
                } else {
                    Message::Surface(app_popup::<SpaceTetherWatchApplet>(
                        |_| Default::default(),
                        move |state: &mut SpaceTetherWatchApplet| {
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
                        Some(Box::new(|state: &SpaceTetherWatchApplet| state.popup_view())),
                    ))
                }
            });

        let tooltip = if blocked > 0 {
            format!("{blocked} coding agent session(s) awaiting approval")
        } else {
            "Space Tether Watch — no blocked sessions".to_string()
        };

        Element::from(self.core.applet.applet_tooltip::<Message>(
            btn,
            tooltip,
            self.popup.is_some(),
            Message::Surface,
            None,
        ))
    }

    fn view_window(&self, _id: Id) -> Element<'_, Message> {
        text::body("Space Tether Watch").into()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

fn unix_socket_watch_stream() -> impl futures_util::Stream<Item = Message> {
    cosmic::iced::stream::channel(32, |mut output: iced_mpsc::Sender<Message>| async move {
        let Ok(sock_path) = paths::watch_socket_path() else {
            futures_util::future::pending::<()>().await;
            return;
        };
        if sock_path.exists() {
            let _ = std::fs::remove_file(&sock_path);
        }
        let Ok(listener) = UnixListener::bind(&sock_path) else {
            futures_util::future::pending::<()>().await;
            return;
        };

        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(event) = serde_json::from_str::<WatchEvent>(&line) {
                    let _ = output.send(Message::SessionEventReceived(event)).await;
                }
            }
        }
    })
}

async fn send_focus_fallback_notification(event: &WatchEvent) -> anyhow::Result<()> {
    let conn = Connection::session().await?;
    let proxy = NotificationsProxy::new(&conn).await?;
    let summary = format!("Agent Waiting: {}", event.agent);
    let body = format!(
        "{} ({})",
        event
            .reason
            .as_deref()
            .unwrap_or("Awaiting approval or user input"),
        event
            .workdir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| event.session_id.clone())
    );
    let _ = proxy
        .notify(
            "Space Tether Watch",
            0,
            "utilities-terminal-symbolic",
            &summary,
            &body,
            vec![],
            HashMap::new(),
            5000,
        )
        .await?;
    Ok(())
}
