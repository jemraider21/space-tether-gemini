use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

use crate::paths;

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
