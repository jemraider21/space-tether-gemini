use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::SpaceTetherConfig;
use crate::runner::{CommandRunner, CommandSpec};
use crate::usage::{HostUsageRecord, UsageSnapshot};

/// Layout helper for Space Tether's Git-based multi-machine sync repository
/// (`~/.local/share/space-tether/sync/`):
/// - `skills/` — Portable agent skills
/// - `config/` — Non-secret RON preferences (never API keys/OAuth tokens)
/// - `usage/<hostname>.json` — Per-machine usage files merged cleanly across hosts
#[derive(Debug, Clone)]
pub struct GitSyncRepo {
    pub root: PathBuf,
}

impl GitSyncRepo {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.root.join("skills")
    }

    pub fn config_dir(&self) -> PathBuf {
        self.root.join("config")
    }

    pub fn usage_dir(&self) -> PathBuf {
        self.root.join("usage")
    }

    pub fn is_git_repo(&self) -> bool {
        self.root.join(".git").exists()
    }

    /// Initializes the local sync repository layout (`skills/`, `config/`, `usage/`) and `git init`.
    pub async fn init(&self, runner: &dyn CommandRunner, remote: Option<&str>) -> Result<()> {
        fs::create_dir_all(self.skills_dir())?;
        fs::create_dir_all(self.config_dir())?;
        fs::create_dir_all(self.usage_dir())?;

        if !self.is_git_repo() {
            let out = runner
                .output(&CommandSpec::new("git").args(["init", "-b", "main"]).workdir(&self.root))
                .await?;
            if !out.success() {
                bail!("git init failed: {}", out.stderr.trim());
            }
        }

        if let Some(url) = remote {
            let set_url = runner
                .output(
                    &CommandSpec::new("git")
                        .args(["remote", "set-url", "origin", url])
                        .workdir(&self.root),
                )
                .await?;
            if !set_url.success() {
                let add = runner
                    .output(
                        &CommandSpec::new("git")
                            .args(["remote", "add", "origin", url])
                            .workdir(&self.root),
                    )
                    .await?;
                if !add.success() {
                    bail!("failed to configure origin remote: {}", add.stderr.trim());
                }
            }
        }

        Ok(())
    }

    /// Exports non-secret RON preferences into `<sync_repo>/config/`.
    pub fn export_config(&self, config: &SpaceTetherConfig) -> Result<()> {
        config.save_to_dir(&self.config_dir())
    }

    /// Writes this host's usage record to `<sync_repo>/usage/<hostname>.json`.
    pub fn write_host_usage(&self, record: &HostUsageRecord) -> Result<PathBuf> {
        let dir = self.usage_dir();
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.json", record.hostname));
        let json = serde_json::to_string_pretty(record)?;
        fs::write(&path, format!("{json}\n"))
            .with_context(|| format!("failed to write host usage {}", path.display()))?;
        Ok(path)
    }

    /// Reads every `usage/<hostname>.json` file in the sync repo and merges them into a single `UsageSnapshot`.
    pub fn load_and_merge_usage(&self) -> Result<UsageSnapshot> {
        let dir = self.usage_dir();
        let mut records = Vec::new();
        if dir.exists() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(&path)
                    && let Ok(record) = serde_json::from_str::<HostUsageRecord>(&raw)
                {
                    records.push(record);
                }
            }
        }
        Ok(UsageSnapshot::merge_hosts(&records))
    }

    /// Runs `git pull --rebase` if the sync repository has an `origin` remote configured.
    pub async fn pull_rebase(&self, runner: &dyn CommandRunner) -> Result<bool> {
        if !self.is_git_repo() || !self.has_origin_remote(runner).await {
            return Ok(false);
        }
        let out = runner
            .output(
                &CommandSpec::new("git")
                    .args(["pull", "--rebase", "--autostash"])
                    .workdir(&self.root),
            )
            .await?;
        if !out.success() {
            bail!("git pull --rebase failed: {}", out.stderr.trim());
        }
        Ok(true)
    }

    /// Stages changes in `config/`, `skills/`, and `usage/`, commits if dirty, and pushes if `origin` exists.
    pub async fn commit_and_push(&self, runner: &dyn CommandRunner, message: &str) -> Result<bool> {
        if !self.is_git_repo() {
            return Ok(false);
        }

        let add = runner
            .output(
                &CommandSpec::new("git")
                    .args(["add", "-A"])
                    .workdir(&self.root),
            )
            .await?;
        if !add.success() {
            bail!("git add failed: {}", add.stderr.trim());
        }

        let status = runner
            .output(
                &CommandSpec::new("git")
                    .args(["status", "--porcelain"])
                    .workdir(&self.root),
            )
            .await?;
        if status.stdout.trim().is_empty() {
            return Ok(false);
        }

        let commit = runner
            .output(
                &CommandSpec::new("git")
                    .args(["commit", "-m", message])
                    .workdir(&self.root),
            )
            .await?;
        if !commit.success() {
            bail!("git commit failed: {}", commit.stderr.trim());
        }

        if self.has_origin_remote(runner).await {
            let push = runner
                .output(&CommandSpec::new("git").args(["push"]).workdir(&self.root))
                .await?;
            if !push.success() {
                bail!("git push failed: {}", push.stderr.trim());
            }
        }

        Ok(true)
    }

    async fn has_origin_remote(&self, runner: &dyn CommandRunner) -> bool {
        runner
            .output(
                &CommandSpec::new("git")
                    .args(["remote", "get-url", "origin"])
                    .workdir(&self.root),
            )
            .await
            .map(|o| o.success())
            .unwrap_or(false)
    }

    /// Copies directory contents recursively from `src` into `<sync_repo>/skills/` if present.
    pub fn import_skills_from(&self, src: &Path) -> Result<usize> {
        if !src.is_dir() {
            return Ok(0);
        }
        fs::create_dir_all(self.skills_dir())?;
        let mut count = 0;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() && path.join("SKILL.md").is_file() {
                let dest = self.skills_dir().join(entry.file_name());
                fs::create_dir_all(&dest)?;
                fs::copy(path.join("SKILL.md"), dest.join("SKILL.md"))?;
                count += 1;
            }
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::NativeCommandRunner;
    use crate::usage::ProviderUsage;
    use chrono::Utc;
    use tempfile::TempDir;

    #[tokio::test]
    async fn init_and_merge_multi_host_usage() {
        let tmp = TempDir::new().unwrap();
        let repo = GitSyncRepo::new(tmp.path().join("sync"));
        let runner = NativeCommandRunner;
        repo.init(&runner, None).await.expect("init sync repo");
        assert!(repo.is_git_repo());

        let rec1 = HostUsageRecord {
            hostname: "workstation".to_string(),
            updated_at: Utc::now(),
            providers: vec![ProviderUsage {
                provider_id: "claude".to_string(),
                display_name: "Claude Code".to_string(),
                active: true,
                session_5h_tokens: 1200,
                session_5h_limit: Some(8000),
                weekly_tokens: 4000,
                weekly_limit: Some(50000),
                source: "local_jsonl".to_string(),
                warning: None,
            }],
            daily_burn: Vec::new(),
        };
        let rec2 = HostUsageRecord {
            hostname: "laptop".to_string(),
            updated_at: Utc::now(),
            providers: vec![ProviderUsage {
                provider_id: "claude".to_string(),
                display_name: "Claude Code".to_string(),
                active: true,
                session_5h_tokens: 800,
                session_5h_limit: None,
                weekly_tokens: 2000,
                weekly_limit: None,
                source: "local_jsonl".to_string(),
                warning: None,
            }],
            daily_burn: Vec::new(),
        };

        repo.write_host_usage(&rec1).unwrap();
        repo.write_host_usage(&rec2).unwrap();

        let merged = repo.load_and_merge_usage().expect("merge");
        assert_eq!(merged.hosts, vec!["laptop", "workstation"]);
        assert_eq!(merged.providers[0].session_5h_tokens, 2000);
        assert_eq!(merged.providers[0].weekly_tokens, 6000);
    }
}
