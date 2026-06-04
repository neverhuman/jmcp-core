use async_trait::async_trait;

use crate::{BrokerError, Result};

use super::{CliExec, CliInvocation, CliOutput};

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
