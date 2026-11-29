mod journal;
mod notify_dbus;

use anyhow::Result;
use space_tether_common::{APP_ID, CrashHistory, SpaceTetherConfig, default_runner, launcher, paths, theme_sync};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_target(false)
        .init();

    info!("Starting Space Tether Crash & Theme Sync Daemon ({APP_ID})");

    // Initial COSMIC-to-TUI theme sync if enabled
    if let Ok(cfg) = SpaceTetherConfig::load_or_default()
        && cfg.theme_sync_enabled
        && let Err(err) = theme_sync::sync_cosmic_theme_to_tuis()
    {
        warn!("initial COSMIC-to-TUI theme sync skipped: {err}");
    }

    let pending_notifications = Arc::new(Mutex::new(HashMap::new()));
    let notifier = match notify_dbus::CrashNotifier::connect(Arc::clone(&pending_notifications)).await {
        Ok(n) => Some(Arc::new(n)),
        Err(err) => {
            warn!("org.freedesktop.Notifications unavailable (running in log-only mode): {err}");
            None
        }
    };

    if let Some(n) = &notifier {
        let n_clone = Arc::clone(n);
        tokio::spawn(async move {
            if let Err(err) = n_clone.listen_actions().await {
                warn!("notification action listener ended: {err}");
            }
        });
    }

    // Background COSMIC theme watcher task
    tokio::spawn(async move {
        watch_cosmic_theme_changes().await;
    });

    // Main coredump journal tailing loop
    let mut dedup = journal::CrashDeduplicator::new(std::time::Duration::from_secs(60));
    let mut rx = journal::spawn_journal_coredump_stream()?;

    while let Some(crash) = rx.recv().await {
        let cfg = SpaceTetherConfig::load_or_default().unwrap_or_default();

        if cfg
            .muted_apps
            .iter()
            .any(|muted| muted.eq_ignore_ascii_case(&crash.executable))
        {
            info!("Ignoring muted crashing app '{}'", crash.executable);
            continue;
        }

        if !dedup.should_emit(&crash.executable, std::time::Instant::now()) {
            info!(
                "Deduplicated repeat crash for '{}' within 60-second window",
                crash.executable
            );
            continue;
        }

        // Persist to crash history for space-tether-app Crash & Watch view
        let mut history = CrashHistory::load_default().unwrap_or_default();
        history.record_event(crash.clone());
        if let Err(err) = history.save_atomic_default() {
            warn!("failed to persist crash history: {err}");
        }

        info!(
            "Detected coredump: {} ({}) PID {}",
            crash.executable, crash.signal, crash.pid
        );

        if let Some(n) = &notifier {
            if let Err(err) = n.notify_crash(&crash).await {
                warn!("failed to send crash desktop notification: {err}");
            }
        } else {
            let _ = (&default_runner, &launcher::spawn_crash_diagnosis);
        }
    }

    Ok(())
}

async fn watch_cosmic_theme_changes() {
    use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
    let (tx, mut rx) = tokio::sync::mpsc::channel::<()>(8);

    let watcher_res = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        if res.is_ok() {
            let _ = tx.try_send(());
        }
    });
    let Ok(mut watcher): Result<RecommendedWatcher, _> = watcher_res else {
        return;
    };

    for dir in [
        paths::cosmic_theme_mode_dir().ok(),
        paths::cosmic_theme_dir(true).ok(),
        paths::cosmic_theme_dir(false).ok(),
    ]
    .into_iter()
    .flatten()
    {
        if dir.exists() {
            let _ = watcher.watch(&dir, RecursiveMode::NonRecursive);
        }
    }

    while rx.recv().await.is_some() {
        if let Ok(cfg) = SpaceTetherConfig::load_or_default()
            && cfg.theme_sync_enabled
            && let Err(err) = theme_sync::sync_cosmic_theme_to_tuis()
        {
            warn!("COSMIC-to-TUI theme sync failed: {err}");
        }
    }
}
