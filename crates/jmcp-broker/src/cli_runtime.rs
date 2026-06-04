use async_trait::async_trait;
use chrono::Utc;
use jmcp_domain::Evidence;

use crate::{
    BrokerError, DiscoveredTool, McpCall, Result, RuntimeHealth, RuntimeOutcome, ToolRuntime,
};

use super::{CliOutput, CliRuntime};

pub(super) async fn run_args(runtime: &CliRuntime, args: Vec<String>) -> Result<RuntimeOutcome> {
    let invocation = runtime.spec.invocation(args);
    let output = runtime.exec.run(invocation).await?;
    let digest = output.digest();
    if !output.success() {
        return Err(BrokerError::NonZeroExit {
            tool: runtime.spec.tool.clone(),
            status: output.status_code(),
            stderr: trim_stream(&output.stderr),
        });
    }
    Ok(outcome_from_output(runtime, &output, digest))
}

fn outcome_from_output(runtime: &CliRuntime, output: &CliOutput, digest: String) -> RuntimeOutcome {
    let evidence = vec![Evidence {
        kind: format!("cli.{}.digest", runtime.spec.tool),
        uri: format!("sha256:{digest}"),
        captured_at: Utc::now(),
    }];
    RuntimeOutcome {
        output: serde_json::json!({
            "tool": runtime.spec.tool,
            "status": output.status_code(),
            "stdout": String::from_utf8_lossy(&output.stdout),
            "stderr": String::from_utf8_lossy(&output.stderr),
        }),
        evidence,
        redacted: false,
        diagnostic_class: None,
    }
}

fn args_from_call(runtime: &CliRuntime, call: &McpCall) -> Result<Vec<String>> {
    let raw = match call.arguments.get("args") {
        None => return Ok(Vec::new()),
        Some(value) => value,
    };
    let array = raw.as_array().ok_or_else(|| BrokerError::Process {
        tool: runtime.spec.tool.clone(),
        detail: "call arguments.args must be a JSON array of strings".to_owned(),
    })?;
    let mut args = Vec::with_capacity(array.len());
    for element in array {
        let token = element.as_str().ok_or_else(|| BrokerError::Process {
            tool: runtime.spec.tool.clone(),
            detail: "each entry in arguments.args must be a string".to_owned(),
        })?;
        args.push(token.to_owned());
    }
    Ok(args)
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
        let args = args_from_call(self, &call)?;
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
