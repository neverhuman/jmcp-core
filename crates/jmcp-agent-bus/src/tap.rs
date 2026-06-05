//! Subprocess tap: run a command and stream its sanitized output onto the bus.

use std::process::Stdio;

use jmcp_domain::agent_bus::{AgentBusEvent, AgentEventKind, ProcessLifecycle, TtyStream};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;

use crate::bus::EventBus;
use crate::sanitize::{redact_secrets, strip_ansi};

/// Outcome of a tapped run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TapReport {
    /// The child's exit code, when it reported one.
    pub exit_code: Option<i32>,
    /// Number of stdout lines published.
    pub stdout_lines: usize,
    /// Number of stderr lines published.
    pub stderr_lines: usize,
}

/// Run `command`, publishing `Started`, one sanitized `TtyChunk` per output
/// line, and `Exited` to `bus` under `agent_id`/`run_id`.
///
/// stdout and stderr are drained concurrently so a chatty stream cannot deadlock
/// against a full pipe buffer. Each line is ANSI-stripped then secret-redacted
/// before it leaves this process.
pub async fn tap_command(
    bus: &dyn EventBus,
    agent_id: &str,
    run_id: &str,
    mut command: Command,
) -> std::io::Result<TapReport> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;

    bus.publish(AgentBusEvent::new(
        agent_id,
        run_id,
        AgentEventKind::ProcessState {
            state: ProcessLifecycle::Started,
            exit_code: None,
        },
    ));

    let stdout = child.stdout.take().expect("piped stdout missing");
    let stderr = child.stderr.take().expect("piped stderr missing");

    let (stdout_lines, stderr_lines) = tokio::join!(
        pump(bus, agent_id, run_id, TtyStream::Stdout, stdout),
        pump(bus, agent_id, run_id, TtyStream::Stderr, stderr),
    );

    let status = child.wait().await?;
    let exit_code = status.code();
    bus.publish(AgentBusEvent::new(
        agent_id,
        run_id,
        AgentEventKind::ProcessState {
            state: ProcessLifecycle::Exited,
            exit_code,
        },
    ));

    Ok(TapReport {
        exit_code,
        stdout_lines,
        stderr_lines,
    })
}

/// Read `reader` line by line, publishing each sanitized, non-empty line.
async fn pump<R: AsyncRead + Unpin>(
    bus: &dyn EventBus,
    agent_id: &str,
    run_id: &str,
    stream: TtyStream,
    reader: R,
) -> usize {
    let mut lines = BufReader::new(reader).lines();
    let mut count = 0;
    while let Ok(Some(line)) = lines.next_line().await {
        let text = redact_secrets(&strip_ansi(&line));
        if text.is_empty() {
            continue;
        }
        bus.publish(AgentBusEvent::new(
            agent_id,
            run_id,
            AgentEventKind::TtyChunk { stream, text },
        ));
        count += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::InMemoryBus;
    use jmcp_domain::agent_bus::AgentEventKind;

    #[tokio::test]
    async fn taps_stdout_and_lifecycle() {
        let bus = InMemoryBus::new();
        let mut command = Command::new("printf");
        command.arg("one\\ntwo\\n");
        let report = tap_command(&bus, "agent-1", "run-1", command)
            .await
            .unwrap();
        assert_eq!(report.exit_code, Some(0));
        assert_eq!(report.stdout_lines, 2);

        let backlog = bus.backlog("agent-1");
        assert!(matches!(
            backlog.first().unwrap().kind,
            AgentEventKind::ProcessState {
                state: ProcessLifecycle::Started,
                ..
            }
        ));
        assert!(matches!(
            backlog.last().unwrap().kind,
            AgentEventKind::ProcessState {
                state: ProcessLifecycle::Exited,
                exit_code: Some(0)
            }
        ));
        let texts: Vec<_> = backlog
            .iter()
            .filter_map(|event| match &event.kind {
                AgentEventKind::TtyChunk { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["one".to_owned(), "two".to_owned()]);
    }

    #[tokio::test]
    async fn redacts_secret_lines() {
        let bus = InMemoryBus::new();
        let mut command = Command::new("printf");
        command.arg("Authorization: Bearer abcdef123456789\\n");
        tap_command(&bus, "agent-2", "run-1", command)
            .await
            .unwrap();
        let leaked = bus.backlog("agent-2").iter().any(|event| {
            matches!(&event.kind, AgentEventKind::TtyChunk { text, .. } if text.contains("abcdef123456789"))
        });
        assert!(!leaked, "secret token must not reach the bus");
    }

    #[tokio::test]
    async fn reports_nonzero_exit() {
        let bus = InMemoryBus::new();
        let mut command = Command::new("sh");
        command.args(["-c", "exit 3"]);
        let report = tap_command(&bus, "agent-3", "run-1", command)
            .await
            .unwrap();
        assert_eq!(report.exit_code, Some(3));
    }
}
