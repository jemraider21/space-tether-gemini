use anyhow::{Context, Result};
use futures_util::StreamExt;
use space_tether_common::{CrashEvent, SpaceTetherConfig, default_runner, launcher};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{info, warn};
use zbus::zvariant::Value;
use zbus::{Connection, proxy};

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

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

pub struct CrashNotifier {
    connection: Connection,
    pending: Arc<Mutex<HashMap<u32, CrashEvent>>>,
}

impl CrashNotifier {
    pub async fn connect(pending: Arc<Mutex<HashMap<u32, CrashEvent>>>) -> Result<Self> {
        let connection = Connection::session()
            .await
            .context("failed to connect to session D-Bus")?;
        Ok(Self {
            connection,
            pending,
        })
    }

    pub async fn notify_crash(&self, crash: &CrashEvent) -> Result<u32> {
        let proxy = NotificationsProxy::new(&self.connection).await?;
        let summary = format!("Crash Detected: {} ({})", crash.executable, crash.signal);
        let body = format!(
            "PID {} exited with {}. Diagnose with your default coding agent or mute alerts for this app.",
            crash.pid, crash.signal
        );
        let actions = vec![
            "diagnose",
            "Diagnose with Agent",
            "mute",
            "Mute App",
        ];
        let mut hints = HashMap::new();
        hints.insert("urgency", Value::U8(2));

        let id = proxy
            .notify(
                "Space Tether",
                0,
                "dialog-error-symbolic",
                &summary,
                &body,
                actions,
                hints,
                0,
            )
            .await?;

        self.pending.lock().await.insert(id, crash.clone());
        Ok(id)
    }

    pub async fn listen_actions(&self) -> Result<()> {
        let proxy = NotificationsProxy::new(&self.connection).await?;
        let mut invoked = proxy.receive_action_invoked().await?;

        while let Some(sig) = invoked.next().await {
            let Ok(args) = sig.args() else {
                continue;
            };
            let crash = {
                let mut map = self.pending.lock().await;
                map.remove(&args.id)
            };
            let Some(crash) = crash else {
                continue;
            };

            match args.action_key.as_str() {
                "diagnose" => {
                    info!(
                        "User clicked Diagnose with Agent for {} (PID {})",
                        crash.executable, crash.pid
                    );
                    let cfg = SpaceTetherConfig::load_or_default().unwrap_or_default();
                    let runner = default_runner();
                    if let Err(err) =
                        launcher::spawn_crash_diagnosis(&cfg, &crash, runner.as_ref()).await
                    {
                        warn!("failed to launch crash diagnosis terminal: {err}");
                    }
                }
                "mute" => {
                    info!("User muted crash alerts for '{}'", crash.executable);
                    let mut cfg = SpaceTetherConfig::load_or_default().unwrap_or_default();
                    if !cfg.muted_apps.contains(&crash.executable) {
                        cfg.muted_apps.push(crash.executable.clone());
                        if let Err(err) = cfg.save() {
                            warn!("failed to save muted app to RON config: {err}");
                        }
                    }
                }
                other => {
                    info!("Unhandled notification action '{other}'");
                }
            }
        }

        Ok(())
    }
}
