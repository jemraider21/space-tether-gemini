use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

use crate::paths;

/// Token usage summary for a single provider over 5-hour session and weekly windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub provider_id: String,
    pub display_name: String,
    pub active: bool,
    pub session_5h_tokens: u64,
    pub session_5h_limit: Option<u64>,
    pub weekly_tokens: u64,
    pub weekly_limit: Option<u64>,
    /// Source of metrics: e.g., `"local_jsonl"`, `"provider_api"`, `"merged_sync"`.
    pub source: String,
    /// Optional degradation warning if an unofficial/API endpoint failed and fell back to local logs.
    pub warning: Option<String>,
}

/// Daily aggregated token burn entry for the Overview chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyTokenBurn {
    pub date: NaiveDate,
    pub total_tokens: u64,
    pub by_provider: BTreeMap<String, u64>,
}

/// Per-host usage file written to `<sync_repo>/usage/<hostname>.json` so `git pull --rebase`
/// aggregates multi-machine usage without merge conflicts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostUsageRecord {
    pub hostname: String,
    pub updated_at: DateTime<Utc>,
    pub providers: Vec<ProviderUsage>,
    pub daily_burn: Vec<DailyTokenBurn>,
}

/// Aggregated multi-machine usage snapshot atomically persisted to
/// `$XDG_CACHE_HOME/space-tether/usage.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSnapshot {
    pub updated_at: DateTime<Utc>,
    pub hosts: Vec<String>,
    pub providers: Vec<ProviderUsage>,
    pub daily_burn: Vec<DailyTokenBurn>,
}

impl UsageSnapshot {
    /// Reads the cached `usage.json` snapshot if it exists.
    pub fn load_default() -> Result<Option<Self>> {
        let path = paths::usage_cache_file()?;
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read usage snapshot {}", path.display()))?;
        let snap = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse usage snapshot {}", path.display()))?;
        Ok(Some(snap))
    }

    /// Atomically writes the usage snapshot to `$XDG_CACHE_HOME/space-tether/usage.json`.
    pub fn write_atomic_default(&self) -> Result<()> {
        let path = paths::usage_cache_file()?;
        self.write_atomic_to(&path)
    }

    /// Atomically writes the usage snapshot to `path` via temp file + rename so `notify` file
    /// watchers in `space-tether-applet` never observe a partially written file.
    pub fn write_atomic_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create cache dir {}", parent.display()))?;
        }
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let serialized =
            serde_json::to_string_pretty(self).context("failed to serialize UsageSnapshot")?;

        let mut tmp = NamedTempFile::new_in(parent)
            .with_context(|| format!("failed to create temp file in {}", parent.display()))?;
        tmp.write_all(serialized.as_bytes())
            .and_then(|_| tmp.write_all(b"\n"))
            .and_then(|_| tmp.flush())?;

        tmp.persist(path)
            .map_err(|e| e.error)
            .with_context(|| format!("failed to atomically persist {}", path.display()))?;
        Ok(())
    }

    /// Merges one or more per-host usage records into a single combined `UsageSnapshot`.
    pub fn merge_hosts(records: &[HostUsageRecord]) -> Self {
        let mut hosts: Vec<String> = records.iter().map(|r| r.hostname.clone()).collect();
        hosts.sort();
        hosts.dedup();

        let mut provider_map: BTreeMap<String, ProviderUsage> = BTreeMap::new();
        let mut daily_map: BTreeMap<NaiveDate, BTreeMap<String, u64>> = BTreeMap::new();

        for record in records {
            for p in &record.providers {
                provider_map
                    .entry(p.provider_id.clone())
                    .and_modify(|existing| {
                        existing.active |= p.active;
                        existing.session_5h_tokens =
                            existing.session_5h_tokens.saturating_add(p.session_5h_tokens);
                        existing.weekly_tokens =
                            existing.weekly_tokens.saturating_add(p.weekly_tokens);
                        if existing.session_5h_limit.is_none() {
                            existing.session_5h_limit = p.session_5h_limit;
                        }
                        if existing.weekly_limit.is_none() {
                            existing.weekly_limit = p.weekly_limit;
                        }
                        if records.len() > 1 {
                            existing.source = "merged_sync".to_string();
                        }
                        if existing.warning.is_none() {
                            existing.warning = p.warning.clone();
                        }
                    })
                    .or_insert_with(|| p.clone());
            }

            for day in &record.daily_burn {
                let by_provider = daily_map.entry(day.date).or_default();
                for (prov, tokens) in &day.by_provider {
                    *by_provider.entry(prov.clone()).or_insert(0) += *tokens;
                }
            }
        }

        let daily_burn = daily_map
            .into_iter()
            .map(|(date, by_provider)| {
                let total_tokens = by_provider.values().copied().sum();
                DailyTokenBurn {
                    date,
                    total_tokens,
                    by_provider,
                }
            })
            .collect();

        Self {
            updated_at: Utc::now(),
            hosts,
            providers: provider_map.into_values().collect(),
            daily_burn,
        }
    }
}

/// Scans local JSONL session logs (e.g., `~/.claude/projects/**/*.jsonl`, `~/.codex/sessions/**/*.jsonl`)
/// as a resilient, graceful-degradation fallback when provider quota endpoints are unavailable.
pub fn collect_local_host_usage(now: DateTime<Utc>) -> HostUsageRecord {
    let hostname = paths::hostname_slug();
    let mut providers = Vec::new();
    let mut daily_totals: BTreeMap<NaiveDate, BTreeMap<String, u64>> = BTreeMap::new();

    if let Ok(home) = paths::home_dir() {
        let sources = [
            ("claude", "Claude Code", home.join(".claude").join("projects")),
            ("codex", "OpenAI Codex", home.join(".codex").join("sessions")),
            ("gemini", "Google Gemini", home.join(".gemini").join("tmp")),
        ];

        for (id, name, root) in sources {
            let usage = scan_jsonl_provider_dir(id, name, &root, now, &mut daily_totals);
            providers.push(usage);
        }
    }

    let daily_burn = daily_totals
        .into_iter()
        .map(|(date, by_provider)| DailyTokenBurn {
            date,
            total_tokens: by_provider.values().copied().sum(),
            by_provider,
        })
        .collect();

    HostUsageRecord {
        hostname,
        updated_at: now,
        providers,
        daily_burn,
    }
}

/// Parses JSONL files recursively under `root` to aggregate 5-hour, 7-day, and per-day token totals.
pub fn scan_jsonl_provider_dir(
    provider_id: &str,
    display_name: &str,
    root: &Path,
    now: DateTime<Utc>,
    daily_totals: &mut BTreeMap<NaiveDate, BTreeMap<String, u64>>,
) -> ProviderUsage {
    let five_hours_ago = now - Duration::hours(5);
    let seven_days_ago = now - Duration::days(7);

    let mut session_5h_tokens = 0u64;
    let mut weekly_tokens = 0u64;
    let mut found_any_logs = false;

    if root.exists() {
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                    found_any_logs = true;
                    let Ok(content) = fs::read_to_string(&path) else {
                        continue;
                    };
                    let fallback_ts = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .map(DateTime::<Utc>::from)
                        .unwrap_or(now);

                    for line in content.lines() {
                        if let Some((ts, tokens)) = extract_jsonl_usage_entry(line, fallback_ts) {
                            if ts >= five_hours_ago {
                                session_5h_tokens = session_5h_tokens.saturating_add(tokens);
                            }
                            if ts >= seven_days_ago {
                                weekly_tokens = weekly_tokens.saturating_add(tokens);
                                let date = ts.date_naive();
                                *daily_totals
                                    .entry(date)
                                    .or_default()
                                    .entry(provider_id.to_string())
                                    .or_insert(0) += tokens;
                            }
                        }
                    }
                }
            }
        }
    }

    ProviderUsage {
        provider_id: provider_id.to_string(),
        display_name: display_name.to_string(),
        active: found_any_logs && weekly_tokens > 0,
        session_5h_tokens,
        session_5h_limit: None,
        weekly_tokens,
        weekly_limit: None,
        source: "local_jsonl".to_string(),
        warning: None,
    }
}

/// Extracts `(timestamp, total_tokens)` from a generic JSONL log line produced by coding agent CLIs.
fn extract_jsonl_usage_entry(
    line: &str,
    fallback_ts: DateTime<Utc>,
) -> Option<(DateTime<Utc>, u64)> {
    let val: serde_json::Value = serde_json::from_str(line).ok()?;
    let usage = val
        .get("usage")
        .or_else(|| val.get("message").and_then(|m| m.get("usage")))?;

    let input = usage
        .get("input_tokens")
        .or_else(|| usage.get("prompt_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let output = usage
        .get("output_tokens")
        .or_else(|| usage.get("completion_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let total = usage
        .get("total_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(input.saturating_add(output));

    if total == 0 {
        return None;
    }

    let ts = val
        .get("timestamp")
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(fallback_ts);

    Some((ts, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn scans_local_jsonl_and_merges_hosts_atomically() {
        let tmp = TempDir::new().expect("temp dir");
        let log_dir = tmp.path().join("claude-logs");
        fs::create_dir_all(&log_dir).unwrap();

        let now = Utc::now();
        let recent = (now - Duration::hours(1)).to_rfc3339();
        let two_days_ago = (now - Duration::days(2)).to_rfc3339();

        let jsonl = format!(
            "{{\"timestamp\":\"{recent}\",\"message\":{{\"usage\":{{\"input_tokens\":500,\"output_tokens\":250}}}}}}\n\
             {{\"timestamp\":\"{two_days_ago}\",\"usage\":{{\"prompt_tokens\":1000,\"completion_tokens\":500}}}}\n"
        );
        fs::write(log_dir.join("session.jsonl"), jsonl).unwrap();

        let mut daily = BTreeMap::new();
        let p = scan_jsonl_provider_dir("claude", "Claude Code", &log_dir, now, &mut daily);
        assert_eq!(p.session_5h_tokens, 750);
        assert_eq!(p.weekly_tokens, 2250);
        assert!(p.active);

        let host_a = HostUsageRecord {
            hostname: "laptop-a".to_string(),
            updated_at: now,
            providers: vec![p.clone()],
            daily_burn: daily
                .into_iter()
                .map(|(date, by_provider)| DailyTokenBurn {
                    date,
                    total_tokens: by_provider.values().copied().sum(),
                    by_provider,
                })
                .collect(),
        };
        let host_b = HostUsageRecord {
            hostname: "desktop-b".to_string(),
            updated_at: now,
            providers: vec![ProviderUsage {
                session_5h_tokens: 250,
                weekly_tokens: 750,
                ..p
            }],
            daily_burn: Vec::new(),
        };

        let merged = UsageSnapshot::merge_hosts(&[host_a, host_b]);
        assert_eq!(merged.hosts, vec!["desktop-b", "laptop-a"]);
        assert_eq!(merged.providers[0].session_5h_tokens, 1000);
        assert_eq!(merged.providers[0].weekly_tokens, 3000);

        let out_file = tmp.path().join("usage.json");
        merged.write_atomic_to(&out_file).expect("atomic write");
        let reloaded = UsageSnapshot::load_from(&out_file)
            .expect("load")
            .expect("some");
        assert_eq!(reloaded.providers[0].weekly_tokens, 3000);
    }
}
