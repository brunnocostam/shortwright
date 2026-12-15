//! Seam for running external programs, so adapters can be tested with a fake
//! runner instead of spawning real processes.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;

/// One program execution: argv + extra environment. Never a shell string,
/// so nothing in `args` is ever interpreted by a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Working directory; `None` inherits the app's.
    pub cwd: Option<PathBuf>,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    #[error("program not found: {0}")]
    NotFound(PathBuf),
    #[error("timed out after {0:?}")]
    Timeout(Duration),
    #[error("i/o error: {0}")]
    Io(String),
}

#[async_trait]
pub trait CommandRunner: Send + Sync {
    /// # Errors
    /// [`RunError`] when the program can't be started or exceeds its timeout.
    async fn run(&self, invocation: &Invocation) -> Result<RunOutput, RunError>;
}

/// Real runner backed by `tokio::process`. The child is killed if the
/// timeout fires or the future is dropped.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokioCommandRunner;

#[async_trait]
impl CommandRunner for TokioCommandRunner {
    async fn run(&self, invocation: &Invocation) -> Result<RunOutput, RunError> {
        let mut command = tokio::process::Command::new(&invocation.program);
        if let Some(cwd) = &invocation.cwd {
            command.current_dir(cwd);
        }
        let child = command
            .args(&invocation.args)
            .envs(invocation.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => RunError::NotFound(invocation.program.clone()),
                _ => RunError::Io(e.to_string()),
            })?;

        let output = tokio::time::timeout(invocation.timeout, child.wait_with_output())
            .await
            .map_err(|_| RunError::Timeout(invocation.timeout))?
            .map_err(|e| RunError::Io(e.to_string()))?;

        Ok(RunOutput {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}
