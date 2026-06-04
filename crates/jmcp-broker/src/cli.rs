//! CLI-driven [`ToolRuntime`] implementation.
//!
//! [`CliRuntime`] runs a local command-line tool as a bounded subprocess,
//! captures its stdout/stderr/exit status, and normalizes the result into a
//! [`RuntimeOutcome`] whose [`Evidence`] is a SHA256 digest of the captured
//! output — mirroring the digest pattern in `jmcp-adapter-jankurai`.
//!
//! The process layer is the [`CliExec`] trait so tests inject a canned executor
//! that returns scripted [`CliOutput`]s with no real subprocess — exactly as
//! [`crate::mcp::McpRuntime`] injects its [`crate::mcp::McpTransport`].
//! Production uses [`TokioCliExec`], which spawns the command under a
//! configurable timeout via `tokio::process`.

use crate::Result;
use async_trait::async_trait;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[path = "cli_exec.rs"]
mod exec;
#[path = "cli_runtime.rs"]
mod runtime;

pub use exec::TokioCliExec;

/// A single CLI invocation request handed to a [`CliExec`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliInvocation {
    /// The program to run (absolute path or a name resolved on `PATH`).
    pub program: PathBuf,
    /// Positional arguments, in order.
    pub args: Vec<String>,
    /// Working directory the process runs in.
    pub working_dir: PathBuf,
    /// Wall-clock budget; the executor terminates the process when exceeded.
    pub timeout: Duration,
    /// Additional environment variables to set for the child, sorted for
    /// deterministic tests.
    pub env: BTreeMap<String, String>,
}

/// The captured result of one CLI invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliOutput {
    /// Process exit code, or `None` when terminated by a signal.
    pub status: Option<i32>,
    /// Captured standard output bytes.
    pub stdout: Vec<u8>,
    /// Captured standard error bytes.
    pub stderr: Vec<u8>,
}

impl CliOutput {
    /// True when the process exited with status zero.
    pub fn success(&self) -> bool {
        self.status == Some(0)
    }

    /// The exit status as an `i32`, using `-1` to denote signal termination.
    fn status_code(&self) -> i32 {
        match self.status {
            Some(code) => code,
            None => -1,
        }
    }

    /// SHA256 digest over `(status, stdout, stderr)`, framed so distinct
    /// streams cannot collide. Mirrors `jmcp-adapter-jankurai::digest_output`.
    pub fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.status_code().to_string().as_bytes());
        hasher.update(b"\0stdout\0");
        hasher.update(&self.stdout);
        hasher.update(b"\0stderr\0");
        hasher.update(&self.stderr);
        hex::encode(hasher.finalize())
    }
}

/// The injectable process layer. Production uses [`TokioCliExec`]; tests inject
/// an in-memory executor returning canned [`CliOutput`]s.
#[async_trait]
pub trait CliExec: Send + Sync {
    /// Run one invocation and return its captured output. A spawn refusal or a
    /// timeout is a [`BrokerError::Process`].
    async fn run(&self, invocation: CliInvocation) -> Result<CliOutput>;
}

/// Static configuration describing the CLI tool a [`CliRuntime`] drives.
#[derive(Clone, Debug)]
pub struct CliSpec {
    /// Stable identifier used in errors and as the runtime kind suffix.
    pub tool: String,
    /// The program to run.
    pub program: PathBuf,
    /// Working directory for every invocation.
    pub working_dir: PathBuf,
    /// Per-invocation timeout.
    pub timeout: Duration,
    /// Environment overrides applied to every invocation.
    pub env: BTreeMap<String, String>,
}

impl CliSpec {
    /// Build a spec for `tool` running `program` in `working_dir` with the
    /// given `timeout` and no extra environment.
    pub fn new(
        tool: impl Into<String>,
        program: impl Into<PathBuf>,
        working_dir: impl Into<PathBuf>,
        timeout: Duration,
    ) -> Self {
        Self {
            tool: tool.into(),
            program: program.into(),
            working_dir: working_dir.into(),
            timeout,
            env: BTreeMap::new(),
        }
    }

    /// Add one environment override, returning the spec for chaining.
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    /// Build the [`CliInvocation`] for `args` from this spec.
    pub fn invocation(&self, args: Vec<String>) -> CliInvocation {
        CliInvocation {
            program: self.program.clone(),
            args,
            working_dir: self.working_dir.clone(),
            timeout: self.timeout,
            env: self.env.clone(),
        }
    }
}

/// A [`ToolRuntime`] that runs a configured CLI tool over an injectable
/// [`CliExec`].
///
/// The runtime exposes a single discovered tool — the configured program — and
/// maps each [`invoke`](ToolRuntime::invoke) into a bounded subprocess whose
/// captured output becomes the [`RuntimeOutcome`]. A non-zero exit is a typed
/// [`BrokerError::NonZeroExit`]; the runtime never reports a failed process as
/// a quiet success.
pub struct CliRuntime {
    spec: CliSpec,
    exec: Arc<dyn CliExec>,
}

impl CliRuntime {
    /// Construct a runtime driving `spec` over `exec`.
    pub fn new(spec: CliSpec, exec: Arc<dyn CliExec>) -> Self {
        Self { spec, exec }
    }

    /// The configured spec.
    pub fn spec(&self) -> &CliSpec {
        &self.spec
    }

    /// Run the configured tool with `args`, enforce a zero exit, and build the
    /// digest-bearing [`RuntimeOutcome`].
    /// See the implementation in `cli_runtime.rs`.
    pub async fn run_args(&self, args: Vec<String>) -> Result<crate::RuntimeOutcome> {
        runtime::run_args(self, args).await
    }
}
