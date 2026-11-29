use anyhow::{Context, Result};
use chrono::Utc;
use space_tether_common::CrashEvent;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

/// systemd-coredump MESSAGE_ID specified in Section 3.4.
pub const COREDUMP_MESSAGE_ID: &str = "fc2e22bc6ee647b6b90729ab34a250b1";

/// Deduplicates rapid repeat crashes for the same executable within a sliding window (60s).
pub struct CrashDeduplicator {
    window: Duration,
    last_seen: HashMap<String, Instant>,
}

impl CrashDeduplicator {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            last_seen: HashMap::new(),
        }
    }

    pub fn should_emit(&mut self, executable: &str, now: Instant) -> bool {
        if let Some(prev) = self.last_seen.get(executable)
            && now.duration_since(*prev) < self.window
        {
            return false;
        }
        self.last_seen.insert(executable.to_string(), now);
        true
    }
}

/// Spawns `journalctl -f -n 0 -o json MESSAGE_ID=fc2e22bc6ee647b6b90729ab34a250b1`
/// and streams parsed `CrashEvent` items over an async channel.
pub fn spawn_journal_coredump_stream() -> Result<mpsc::Receiver<CrashEvent>> {
    let mut child = Command::new("journalctl")
        .args([
            "-f",
            "-n",
            "0",
            "-o",
            "json",
            &format!("MESSAGE_ID={COREDUMP_MESSAGE_ID}"),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to spawn journalctl to watch systemd-coredump events")?;

    let stdout = child
        .stdout
        .take()
        .context("journalctl stdout unavailable")?;

    let (tx, rx) = mpsc::channel(32);

    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(event) = parse_journal_coredump_json(&line)
                && tx.send(event).await.is_err()
            {
                break;
            }
        }
        let _ = child.kill().await;
    });

    Ok(rx)
}

/// Parses a single `journalctl -o json` line for `systemd-coredump` into a `CrashEvent`.
pub fn parse_journal_coredump_json(line: &str) -> Option<CrashEvent> {
    let val: serde_json::Value = serde_json::from_str(line).ok()?;

    let pid = val
        .get("COREDUMP_PID")
        .and_then(value_to_u32)
        .or_else(|| val.get("_PID").and_then(value_to_u32))?;

    let raw_exe = val
        .get("COREDUMP_COMM")
        .or_else(|| val.get("COREDUMP_EXE"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");

    let executable = Path::new(raw_exe)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(raw_exe)
        .to_string();

    let signal = val
        .get("COREDUMP_SIGNAL_NAME")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .or_else(|| {
            val.get("COREDUMP_SIGNAL")
                .and_then(value_to_u32)
                .map(signal_name)
        })
        .unwrap_or_else(|| "SIGSEGV".to_string());

    let unit = val
        .get("COREDUMP_UNIT")
        .or_else(|| val.get("_SYSTEMD_UNIT"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    Some(CrashEvent {
        pid,
        executable,
        signal,
        unit,
        timestamp: Utc::now(),
    })
}

fn value_to_u32(v: &serde_json::Value) -> Option<u32> {
    v.as_u64()
        .map(|n| n as u32)
        .or_else(|| v.as_str().and_then(|s| s.parse::<u32>().ok()))
}

fn signal_name(num: u32) -> String {
    match num {
        4 => "SIGILL".to_string(),
        6 => "SIGABRT".to_string(),
        7 => "SIGBUS".to_string(),
        8 => "SIGFPE".to_string(),
        11 => "SIGSEGV".to_string(),
        other => format!("SIG({other})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_coredump_json_and_deduplicates_within_60s() {
        let sample = r#"{
            "MESSAGE_ID": "fc2e22bc6ee647b6b90729ab34a250b1",
            "COREDUMP_PID": "9812",
            "COREDUMP_EXE": "/usr/bin/rust-analyzer",
            "COREDUMP_SIGNAL": "11",
            "COREDUMP_UNIT": "app-cosmic.scope"
        }"#;

        let ev = parse_journal_coredump_json(sample).expect("parsed");
        assert_eq!(ev.pid, 9812);
        assert_eq!(ev.executable, "rust-analyzer");
        assert_eq!(ev.signal, "SIGSEGV");
        assert_eq!(ev.unit.as_deref(), Some("app-cosmic.scope"));

        let mut dedup = CrashDeduplicator::new(Duration::from_secs(60));
        let t0 = Instant::now();
        assert!(dedup.should_emit("rust-analyzer", t0));
        assert!(!dedup.should_emit("rust-analyzer", t0 + Duration::from_secs(30)));
        assert!(dedup.should_emit("rust-analyzer", t0 + Duration::from_secs(61)));
    }
}
