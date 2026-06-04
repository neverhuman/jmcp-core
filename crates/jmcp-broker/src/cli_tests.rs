//! Deterministic, offline tests for [`crate::cli::CliRuntime`].
//!
//! A [`CannedExec`] returns a scripted [`CliOutput`] and records the invocation
//! it received, so the subprocess contract is exercised with no real process —
//! mirroring the canned-transport pattern in `tests.rs`.

use crate::cli::{CliExec, CliInvocation, CliOutput, CliRuntime, CliSpec};
use crate::{BrokerError, McpCall, ToolRuntime};
use async_trait::async_trait;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// An executor that answers each `run` with the next scripted output and
/// records every invocation it was handed.
struct CannedExec {
    outputs: Mutex<std::collections::VecDeque<CliOutput>>,
    invocations: Mutex<Vec<CliInvocation>>,
}

impl CannedExec {
    fn new(outputs: Vec<CliOutput>) -> Arc<Self> {
        Arc::new(Self {
            outputs: Mutex::new(outputs.into_iter().collect()),
            invocations: Mutex::new(Vec::new()),
        })
    }

    fn last(&self) -> CliInvocation {
        self.invocations
            .lock()
            .expect("invocations lock")
            .last()
            .cloned()
            .expect("at least one invocation recorded")
    }

    fn count(&self) -> usize {
        self.invocations.lock().expect("invocations lock").len()
    }
}

#[async_trait]
impl CliExec for CannedExec {
    async fn run(&self, invocation: CliInvocation) -> crate::Result<CliOutput> {
        self.invocations
            .lock()
            .expect("invocations lock")
            .push(invocation);
        let next = self
            .outputs
            .lock()
            .expect("outputs lock")
            .pop_front()
            .expect("a scripted output for every run");
        Ok(next)
    }
}

fn output(status: i32, stdout: &str, stderr: &str) -> CliOutput {
    CliOutput {
        status: Some(status),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

fn spec() -> CliSpec {
    CliSpec::new(
        "echo",
        "/usr/bin/echo",
        "/home/ubuntu/jmcp-worktrees/godmode-broker",
        Duration::from_secs(5),
    )
}

#[tokio::test]
async fn invoke_runs_program_and_digests_output() {
    let exec = CannedExec::new(vec![output(0, "hello world", "")]);
    let runtime = CliRuntime::new(spec(), exec.clone());

    let outcome = runtime
        .invoke(McpCall::new("echo", json!({ "args": ["hello", "world"] })))
        .await
        .expect("invoke succeeds");

    // The recorded invocation carried the exact positional args.
    assert_eq!(exec.count(), 1);
    let invocation = exec.last();
    assert_eq!(invocation.program.display().to_string(), "/usr/bin/echo");
    assert_eq!(
        invocation.args,
        vec!["hello".to_owned(), "world".to_owned()]
    );

    assert_eq!(outcome.output["stdout"], json!("hello world"));
    assert_eq!(outcome.output["status"], json!(0));
    assert!(!outcome.redacted);
    assert!(outcome.diagnostic_class.is_none());

    // Evidence is a SHA256 digest of the captured output.
    assert_eq!(outcome.evidence.len(), 1);
    assert_eq!(outcome.evidence[0].kind, "cli.echo.digest");
    assert!(outcome.evidence[0].uri.starts_with("sha256:"));
}

#[tokio::test]
async fn digest_is_stable_for_identical_output() {
    let one = output(0, "same", "stream");
    let two = output(0, "same", "stream");
    assert_eq!(one.digest(), two.digest());

    let different = output(0, "same", "stream-different");
    assert_ne!(one.digest(), different.digest());

    // Status framing changes the digest even with identical streams.
    let other_status = output(1, "same", "stream");
    assert_ne!(one.digest(), other_status.digest());
}

#[tokio::test]
async fn non_zero_exit_is_a_typed_error() {
    let exec = CannedExec::new(vec![output(2, "", "boom: missing config")]);
    let runtime = CliRuntime::new(spec(), exec.clone());

    let err = runtime
        .invoke(McpCall::new("echo", json!({ "args": [] })))
        .await
        .expect_err("a non-zero exit must surface as a typed error");
    match err {
        BrokerError::NonZeroExit {
            tool,
            status,
            stderr,
        } => {
            assert_eq!(tool, "echo");
            assert_eq!(status, 2);
            assert_eq!(stderr, "boom: missing config");
        }
        other => panic!("expected NonZeroExit, got {other:?}"),
    }
}

#[tokio::test]
async fn signal_termination_reports_status_minus_one() {
    let killed = CliOutput {
        status: None,
        stdout: Vec::new(),
        stderr: b"terminated".to_vec(),
    };
    let exec = CannedExec::new(vec![killed]);
    let runtime = CliRuntime::new(spec(), exec.clone());

    let err = runtime
        .invoke(McpCall::new("echo", json!({})))
        .await
        .expect_err("signal termination is not a zero exit");
    match err {
        BrokerError::NonZeroExit { status, .. } => assert_eq!(status, -1),
        other => panic!("expected NonZeroExit, got {other:?}"),
    }
}

#[tokio::test]
async fn non_array_args_fails_closed_before_running() {
    let exec = CannedExec::new(vec![]);
    let runtime = CliRuntime::new(spec(), exec.clone());

    let err = runtime
        .invoke(McpCall::new("echo", json!({ "args": "not-an-array" })))
        .await
        .expect_err("a non-array args must fail closed");
    assert!(matches!(err, BrokerError::Process { .. }));
    // No process was run because the argument contract failed first.
    assert_eq!(exec.count(), 0);
}

#[tokio::test]
async fn non_string_arg_element_fails_closed() {
    let exec = CannedExec::new(vec![]);
    let runtime = CliRuntime::new(spec(), exec.clone());

    let err = runtime
        .invoke(McpCall::new("echo", json!({ "args": ["ok", 7] })))
        .await
        .expect_err("a non-string arg element must fail closed");
    assert!(matches!(err, BrokerError::Process { .. }));
    assert_eq!(exec.count(), 0);
}

#[tokio::test]
async fn discover_exposes_the_configured_tool() {
    let exec = CannedExec::new(vec![]);
    let runtime = CliRuntime::new(spec(), exec);

    let tools = runtime.discover().await.expect("discover succeeds");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "echo");
    assert_eq!(
        tools[0].input_schema["properties"]["args"]["type"],
        json!("array")
    );
}

#[tokio::test]
async fn health_reports_runnable_for_a_configured_spec() {
    let exec = CannedExec::new(vec![]);
    let runtime = CliRuntime::new(spec(), exec);

    let health = runtime.health().await.expect("health succeeds");
    assert!(health.reachable);
    assert_eq!(health.kind, "cli");
    assert!(health.detail.contains("echo"));
}

#[tokio::test]
async fn health_fails_closed_on_empty_program() {
    let bad = CliSpec::new("broken", "", ".", Duration::from_secs(5));
    let exec = CannedExec::new(vec![]);
    let runtime = CliRuntime::new(bad, exec);

    let err = runtime
        .health()
        .await
        .expect_err("an empty program path is not runnable");
    assert!(matches!(err, BrokerError::Process { .. }));
}

#[tokio::test]
async fn dry_run_runs_the_real_subprocess() {
    // dry_run on a CLI tool runs the process, so the recorded streams are real.
    let exec = CannedExec::new(vec![output(0, "preview", "")]);
    let runtime = CliRuntime::new(spec(), exec.clone());

    let outcome = runtime
        .dry_run(McpCall::new("echo", json!({ "args": ["preview"] })))
        .await
        .expect("dry_run succeeds");
    assert_eq!(outcome.output["stdout"], json!("preview"));
    assert_eq!(exec.count(), 1);
}
