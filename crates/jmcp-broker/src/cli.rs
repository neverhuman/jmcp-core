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

use crate::{
    BrokerError, DiscoveredTool, McpCall, Result, RuntimeHealth, RuntimeOutcome, ToolRuntime,
};
use async_trait::async_trait;
use chrono::Utc;
use jmcp_domain::Evidence;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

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

    /// Read the `arguments` of a [`McpCall`] into an ordered argument vector.
    ///
    /// Two shapes are accepted, both fail-closed when malformed:
    /// * `{ "args": ["audit", "."] }` — an explicit ordered array of strings.
    /// * `[]` arguments — runs the program with no arguments.
    ///
    /// A non-array `args`, or a non-string element, is a typed
    /// [`BrokerError::Process`] so a caller cannot smuggle a non-string token
    /// past the argument contract.
    fn args_from_call(&self, call: &McpCall) -> Result<Vec<String>> {
        let raw = match call.arguments.get("args") {
            None => return Ok(Vec::new()),
            Some(value) => value,
        };
        let array = raw.as_array().ok_or_else(|| BrokerError::Process {
            tool: self.spec.tool.clone(),
            detail: "call arguments.args must be a JSON array of strings".to_owned(),
        })?;
        let mut args = Vec::with_capacity(array.len());
        for element in array {
            let token = element.as_str().ok_or_else(|| BrokerError::Process {
                tool: self.spec.tool.clone(),
                detail: "each entry in arguments.args must be a string".to_owned(),
            })?;
            args.push(token.to_owned());
        }
        Ok(args)
    }

    /// Run the configured tool with `args`, enforce a zero exit, and build the
    /// digest-bearing [`RuntimeOutcome`].
    pub async fn run_args(&self, args: Vec<String>) -> Result<RuntimeOutcome> {
        let invocation = self.spec.invocation(args);
        let output = self.exec.run(invocation).await?;
        let digest = output.digest();
        if !output.success() {
            return Err(BrokerError::NonZeroExit {
                tool: self.spec.tool.clone(),
                status: output.status_code(),
                stderr: trim_stream(&output.stderr),
            });
        }
        Ok(self.outcome_from_output(&output, digest))
    }

    /// Map a successful [`CliOutput`] into a [`RuntimeOutcome`].
    fn outcome_from_output(&self, output: &CliOutput, digest: String) -> RuntimeOutcome {
        let evidence = vec![Evidence {
            kind: format!("cli.{}.digest", self.spec.tool),
            uri: format!("sha256:{digest}"),
            captured_at: Utc::now(),
        }];
        RuntimeOutcome {
            output: serde_json::json!({
                "tool": self.spec.tool,
                "status": output.status_code(),
                "stdout": String::from_utf8_lossy(&output.stdout),
                "stderr": String::from_utf8_lossy(&output.stderr),
            }),
            evidence,
            redacted: false,
            diagnostic_class: None,
        }
    }
}

#[async_trait]
impl ToolRuntime for CliRuntime {
    fn kind(&self) -> &str {
        "cli"
    }

    async fn discover(&self) -> Result<Vec<DiscoveredTool>> {
        Ok(vec![DiscoveredTool {
            name: self.spec.tool.clone(),
            description: format!(
                "local CLI tool {} run as a bounded subprocess",
                self.spec.program.display()
            ),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "ordered command-line arguments"
                    }
                }
            }),
            read_only: false,
        }])
    }

    async fn health(&self) -> Result<RuntimeHealth> {
        // Liveness is a contract check, not a process run: a configured program
        // with a non-empty path and a positive timeout is the runnable state.
        let runnable = !self.spec.program.as_os_str().is_empty() && !self.spec.timeout.is_zero();
        if !runnable {
            return Err(BrokerError::Process {
                tool: self.spec.tool.clone(),
                detail: "cli spec has an empty program path or a zero timeout".to_owned(),
            });
        }
        Ok(RuntimeHealth {
            reachable: true,
            kind: self.kind().to_owned(),
            detail: format!(
                "cli tool {} is configured (program {}, timeout {}s)",
                self.spec.tool,
                self.spec.program.display(),
                self.spec.timeout.as_secs()
            ),
        })
    }

    async fn dry_run(&self, call: McpCall) -> Result<RuntimeOutcome> {
        // A subprocess CLI tool has no provider-side dry-run negotiation; the
        // runtime treats dry_run as invoke so callers reading `output` see the
        // captured streams the process actually produced.
        self.invoke(call).await
    }

    async fn invoke(&self, call: McpCall) -> Result<RuntimeOutcome> {
        let args = self.args_from_call(&call)?;
        self.run_args(args).await
    }
}

/// Trim a captured byte stream into a lossy, bounded string for error messages.
fn trim_stream(stream: &[u8]) -> String {
    const MAX: usize = 512;
    let text = String::from_utf8_lossy(stream);
    let trimmed = text.trim();
    if trimmed.len() <= MAX {
        trimmed.to_owned()
    } else {
        // Truncate on a UTF-8 char boundary: stderr whose byte MAX lands inside
        // a multi-byte char (incl. the U+FFFD replacement char) would panic.
        let end = (0..=MAX)
            .rev()
            .find(|&i| trimmed.is_char_boundary(i))
            .unwrap_or(0);
        format!("{}…", &trimmed[..end])
    }
}

#[cfg(test)]
mod trim_stream_tests {
    use super::trim_stream;

    #[test]
    fn truncates_on_a_char_boundary_without_panicking() {
        let mut bytes = vec![b'a'; 511];
        bytes.extend("€€€€".as_bytes()); // byte 512 lands inside the first '€'
        let out = trim_stream(&bytes); // must not panic on a non-boundary slice
        assert!(out.ends_with('…'));
        assert!(out.trim_end_matches('…').len() <= 512);
    }
}

/// Production [`CliExec`] over `tokio::process`.
///
/// Spawns the configured program with piped stdout/stderr under the
/// invocation's timeout. A spawn refusal, a non-collectable output, or a
/// timeout maps to [`BrokerError::Process`]; the bounded wait guarantees the
/// runtime cannot block indefinitely on a wedged child.
pub struct TokioCliExec;

#[async_trait]
impl CliExec for TokioCliExec {
    async fn run(&self, invocation: CliInvocation) -> Result<CliOutput> {
        let tool = invocation
            .program
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| invocation.program.display().to_string());

        let mut command = tokio::process::Command::new(&invocation.program);
        command
            .args(&invocation.args)
            .current_dir(&invocation.working_dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        for (key, value) in &invocation.env {
            command.env(key, value);
        }

        let collected = tokio::time::timeout(invocation.timeout, command.output()).await;
        let output = match collected {
            Err(_) => {
                return Err(BrokerError::Process {
                    tool,
                    detail: format!(
                        "process exceeded the {}s timeout budget",
                        invocation.timeout.as_secs()
                    ),
                });
            }
            Ok(Err(spawn_error)) => {
                return Err(BrokerError::Process {
                    tool,
                    detail: format!("failed to spawn process: {spawn_error}"),
                });
            }
            Ok(Ok(output)) => output,
        };

        Ok(CliOutput {
            status: output.status.code(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}
