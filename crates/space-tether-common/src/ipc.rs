use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

use crate::paths;
use crate::runner::{CommandRunner, CommandSpec};

/// Current execution status reported by a background coding agent session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    Blocked,
    Idle,
    Completed,
}

/// Newline-delimited JSON event sent to `$XDG_RUNTIME_DIR/space-tether-watch.sock`
/// by Claude Code hooks, tmux pane monitors, or `tether watch-report`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchEvent {
    pub session_id: String,
    pub agent: String,
    pub status: SessionStatus,
    pub reason: Option<String>,
    pub workdir: Option<PathBuf>,
    pub tmux_pane: Option<String>,
    pub pid: Option<u32>,
    pub timestamp: DateTime<Utc>,
}

/// Coredump metadata captured by `space-tether-crash` from `systemd-coredump`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashEvent {
    pub pid: u32,
    pub executable: String,
    pub signal: String,
    pub unit: Option<String>,
    pub timestamp: DateTime<Utc>,
}

/// Recent crash history persisted atomically to `$XDG_CACHE_HOME/space-tether/crashes.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashHistory {
    pub events: Vec<CrashEvent>,
}

impl CrashHistory {
    pub fn load_default() -> Result<Self> {
        let path = paths::crashes_history_file()?;
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn record_event(&mut self, event: CrashEvent) {
        self.events.insert(0, event);
        self.events.truncate(50);
    }

    pub fn save_atomic_default(&self) -> Result<()> {
        let path = paths::crashes_history_file()?;
        self.save_atomic_to(&path)
    }

    pub fn save_atomic_to(&self, path: &Path) -> Result<()> {
        write_json_atomic(path, self)
    }
}

/// Snapshot of active/blocked agent sessions persisted by `space-tether-watch`
/// to `$XDG_CACHE_HOME/space-tether/sessions.json` for `space-tether-app`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSessionsSnapshot {
    pub updated_at: Option<DateTime<Utc>>,
    pub sessions: BTreeMap<String, WatchEvent>,
}

impl ActiveSessionsSnapshot {
    pub fn load_default() -> Result<Self> {
        let path = paths::sessions_state_file()?;
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn upsert(&mut self, event: WatchEvent) {
        self.updated_at = Some(Utc::now());
        if event.status == SessionStatus::Completed {
            self.sessions.remove(&event.session_id);
        } else {
            self.sessions.insert(event.session_id.clone(), event);
        }
    }

    pub fn blocked_count(&self) -> usize {
        self.sessions
            .values()
            .filter(|e| e.status == SessionStatus::Blocked)
            .count()
    }

    pub fn save_atomic_default(&self) -> Result<()> {
        let path = paths::sessions_state_file()?;
        self.save_atomic_to(&path)
    }

    pub fn save_atomic_to(&self, path: &Path) -> Result<()> {
        write_json_atomic(path, self)
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let json = serde_json::to_string_pretty(value)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(json.as_bytes())
        .and_then(|_| tmp.write_all(b"\n"))
        .and_then(|_| tmp.flush())?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Switches tmux pane (`tmux select-pane`) when available and returns a descriptive result.
/// Wayland compositor toplevel focus can be performed via `ext-foreign-toplevel-management-v1`
/// or fall back to a desktop notification when compositor focus is restricted.
pub async fn focus_agent_session(event: &WatchEvent, runner: &dyn CommandRunner) -> Result<String> {
    let mut actions = Vec::new();
    if let Some(pane) = &event.tmux_pane {
        let out = runner
            .output(&CommandSpec::new("tmux").args(["select-pane", "-t", pane]))
            .await;
        if let Ok(o) = out
            && o.success()
        {
            actions.push(format!("switched tmux pane {pane}"));
        }
    }

    if actions.is_empty() {
        Ok(format!(
            "Session '{}' ({}) is waiting in {}",
            event.session_id,
            event.agent,
            event
                .workdir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "terminal".to_string())
        ))
    } else {
        Ok(actions.join("; "))
    }
}

/// Sends a newline-delimited JSON `WatchEvent` to the default watch socket.
pub async fn send_watch_event(event: &WatchEvent) -> Result<()> {
    let socket = paths::watch_socket_path()?;
    send_watch_event_to(&socket, event).await
}

/// Sends a newline-delimited JSON `WatchEvent` to a specific Unix socket path.
pub async fn send_watch_event_to(socket_path: &Path, event: &WatchEvent) -> Result<()> {
    let mut stream = UnixStream::connect(socket_path).await.with_context(|| {
        format!(
            "failed to connect to watch socket at {} (is space-tether-watch running?)",
            socket_path.display()
        )
    })?;
    let mut payload = serde_json::to_string(event).context("failed to serialize WatchEvent")?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .await
        .context("failed to write WatchEvent to Unix socket")?;
    stream.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::UnixListener;

    #[tokio::test]
    async fn watch_event_round_trips_over_unix_socket() {
        let tmp = TempDir::new().expect("temp dir");
        let sock = tmp.path().join("watch.sock");
        let listener = UnixListener::bind(&sock).expect("bind unix socket");

        let event = WatchEvent {
            session_id: "sess-1".to_string(),
            agent: "claude".to_string(),
            status: SessionStatus::Blocked,
            reason: Some("Awaiting bash approval".to_string()),
            workdir: Some(PathBuf::from("/tmp/repo")),
            tmux_pane: Some("%1".to_string()),
            pid: Some(4242),
            timestamp: Utc::now(),
        };

        let expected = event.clone();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).await.expect("read line");
            let parsed: WatchEvent = serde_json::from_str(&line).expect("parse json");
            assert_eq!(parsed, expected);
        });

        send_watch_event_to(&sock, &event)
            .await
            .expect("send event");
        server.await.expect("server join");
    }
}
