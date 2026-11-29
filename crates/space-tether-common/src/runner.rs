use anyhow::{Context, Result};
use async_trait::async_trait;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::process::Command;

/// Structured command specification executed via `CommandRunner`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub workdir: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
}

impl CommandSpec {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            workdir: None,
            env: BTreeMap::new(),
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn workdir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.workdir = Some(dir.into());
        self
    }

    pub fn env(mut self, key: impl Into<String>, val: impl Into<String>) -> Self {
        self.env.insert(key.into(), val.into());
        self
    }
}

/// Captured command execution result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.status_code == 0
    }
}

/// Abstraction over host command execution so Space Tether runs natively via
/// `tokio::process::Command` and can swap cleanly to `flatpak-spawn --host` in Flatpak builds.
#[async_trait]
pub trait CommandRunner: Send + Sync {
    /// Runs a command to completion and captures stdout/stderr.
    async fn output(&self, spec: &CommandSpec) -> Result<CommandOutput>;

    /// Runs a command inheriting stdio (interactive terminal/TUI or streaming output) and waits for exit code.
    async fn status(&self, spec: &CommandSpec) -> Result<i32>;

    /// Spawns a detached background process (e.g., launching a terminal window) and returns its PID if available.
    async fn spawn_detached(&self, spec: &CommandSpec) -> Result<Option<u32>>;
}

/// Native host command runner backed by `tokio::process::Command`.
#[derive(Debug, Default, Clone)]
pub struct NativeCommandRunner;

impl NativeCommandRunner {
    fn build_command(spec: &CommandSpec) -> Command {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args);
        if let Some(dir) = &spec.workdir {
            cmd.current_dir(dir);
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        cmd
    }
}

#[async_trait]
impl CommandRunner for NativeCommandRunner {
    async fn output(&self, spec: &CommandSpec) -> Result<CommandOutput> {
        let output = Self::build_command(spec)
            .output()
            .await
            .with_context(|| format!("failed to execute '{}'", spec.program))?;

        Ok(CommandOutput {
            status_code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    async fn status(&self, spec: &CommandSpec) -> Result<i32> {
        let status = Self::build_command(spec)
            .status()
            .await
            .with_context(|| format!("failed to execute '{}'", spec.program))?;
        Ok(status.code().unwrap_or(-1))
    }

    async fn spawn_detached(&self, spec: &CommandSpec) -> Result<Option<u32>> {
        let child = Self::build_command(spec)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("failed to spawn '{}'", spec.program))?;
        Ok(child.id())
    }
}

/// Flatpak host command runner wrapping invocations with `flatpak-spawn --host`.
#[derive(Debug, Default, Clone)]
pub struct FlatpakHostCommandRunner;

impl FlatpakHostCommandRunner {
    fn build_command(spec: &CommandSpec) -> Command {
        let mut cmd = Command::new("flatpak-spawn");
        cmd.arg("--host");
        if let Some(dir) = &spec.workdir {
            cmd.arg(format!("--directory={}", dir.display()));
        }
        for (k, v) in &spec.env {
            cmd.arg(format!("--env={k}={v}"));
        }
        cmd.arg(&spec.program);
        cmd.args(&spec.args);
        cmd
    }
}

#[async_trait]
impl CommandRunner for FlatpakHostCommandRunner {
    async fn output(&self, spec: &CommandSpec) -> Result<CommandOutput> {
        let output = Self::build_command(spec)
            .output()
            .await
            .with_context(|| format!("failed to execute '{}' via flatpak-spawn", spec.program))?;

        Ok(CommandOutput {
            status_code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    async fn status(&self, spec: &CommandSpec) -> Result<i32> {
        let status = Self::build_command(spec)
            .status()
            .await
            .with_context(|| format!("failed to execute '{}' via flatpak-spawn", spec.program))?;
        Ok(status.code().unwrap_or(-1))
    }

    async fn spawn_detached(&self, spec: &CommandSpec) -> Result<Option<u32>> {
        let child = Self::build_command(spec)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("failed to spawn '{}' via flatpak-spawn", spec.program))?;
        Ok(child.id())
    }
}

/// Selects `FlatpakHostCommandRunner` when running inside a Flatpak sandbox (`/.flatpak-info`),
/// otherwise returns `NativeCommandRunner`.
pub fn default_runner() -> Arc<dyn CommandRunner> {
    if Path::new("/.flatpak-info").exists() {
        Arc::new(FlatpakHostCommandRunner)
    } else {
        Arc::new(NativeCommandRunner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn native_runner_captures_stdout() {
        let runner = NativeCommandRunner;
        let spec = CommandSpec::new("echo").arg("space-tether");
        let out = runner.output(&spec).await.expect("echo runs");
        assert!(out.success());
        assert_eq!(out.stdout.trim(), "space-tether");
    }
}
