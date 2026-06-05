use jmcp_broker::{BrokerError, McpCall, RuntimeOutcome, ToolRuntime};
use jmcp_domain::CapabilityCard;
use serde_json::{json, Value};

use super::BrokerExecution;
use crate::toolplane::support::evidence;
use crate::AppState;

/// Drive an external MCP-runtime capability through the injected runtime. A
/// transport/JSON-RPC failure becomes a `Failed` observation with a concrete
/// `runtime_unreachable` diagnostic.
pub(super) fn execute_mcp_capability(
    state: &AppState,
    capability: &CapabilityCard,
    upstream_tool: String,
    input: Value,
) -> BrokerExecution {
    let arguments = if input.is_object() || input.is_null() {
        input
    } else {
        json!({ "value": input })
    };
    let call = McpCall::new(upstream_tool.clone(), arguments);
    let runtime = mcp_runtime_for_capability(state, capability);
    match invoke_runtime_blocking(runtime, call) {
        Ok(outcome) => BrokerExecution::from_runtime_outcome(&capability.id, outcome),
        Err(err) => runtime_unreachable(capability, &upstream_tool, &err),
    }
}

/// Resolve a JMCP capability id to the upstream jeryu-mcp wire tool it brokers.
pub(super) fn mcp_upstream_tool(capability_id: &str) -> Option<String> {
    match capability_id {
        "jeryu.system.snapshot" => Some("jeryu.get_system_snapshot".to_owned()),
        "jeryu.ci.evidence" => None,
        "jeryu.codegraph.query"
        | "jeryu.code.symbols.search"
        | "jeryu.code.definition"
        | "jeryu.code.references"
        | "jeryu.code.impact"
        | "jeryu.code.crate.reverse_deps" => Some(capability_id.to_owned()),
        "jekko.reason" | "jekko.worker.run" => Some("worker_run".to_owned()),
        "jekko.context_pack" => Some("context_pack".to_owned()),
        "jekko.quota_status" => Some("quota_status".to_owned()),
        "jekko.model_roster" => Some("model_roster".to_owned()),
        "jekko.job.status" => Some("job_status".to_owned()),
        "jekko.job.result" => Some("job_result".to_owned()),
        "jekko.job.artifact" => Some("job_artifact".to_owned()),
        id if id.starts_with("jnoccio.") => id.strip_prefix("jnoccio.").map(str::to_owned),
        id if id.starts_with("jekko.") && id.contains('_') => {
            id.strip_prefix("jekko.").map(str::to_owned)
        }
        id if id.starts_with("jeryu.") => Some(id.to_owned()),
        _ => None,
    }
}

fn mcp_runtime_for_capability(
    state: &AppState,
    capability: &CapabilityCard,
) -> std::sync::Arc<dyn ToolRuntime> {
    if matches!(capability.provider.as_str(), "jekko" | "jnoccio")
        || capability.id.starts_with("jekko.")
        || capability.id.starts_with("jnoccio.")
    {
        std::sync::Arc::new(crate::toolplane::default_jnoccio_mcp_runtime())
    } else {
        state.runtime.clone()
    }
}

pub(super) fn runtime_not_wired(capability: &CapabilityCard) -> BrokerExecution {
    BrokerExecution::failed(
        "runtime_not_wired",
        json!({
            "accepted": false,
            "operation": capability.id,
            "provider": capability.provider,
            "transport": capability.transport,
            "reason": "no approved read-only runtime is wired for this capability yet",
        }),
        vec![evidence(
            "broker.runtime.missing",
            &format!("jmcp://capability/{}/runtime", capability.id),
        )],
    )
}

fn runtime_unreachable(
    capability: &CapabilityCard,
    upstream_tool: &str,
    err: &BrokerError,
) -> BrokerExecution {
    BrokerExecution::failed(
        "runtime_unreachable",
        json!({
            "accepted": false,
            "operation": capability.id,
            "provider": capability.provider,
            "transport": capability.transport,
            "upstreamTool": upstream_tool,
            "reason": err.to_string(),
        }),
        vec![evidence(
            "broker.runtime.unreachable",
            &format!("jmcp://capability/{}/runtime", capability.id),
        )],
    )
}

fn invoke_runtime_blocking(
    runtime: std::sync::Arc<dyn jmcp_broker::ToolRuntime>,
    call: McpCall,
) -> jmcp_broker::Result<RuntimeOutcome> {
    std::thread::scope(|scope| {
        scope
            .spawn(move || {
                let executor = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|err| BrokerError::Transport {
                        endpoint: "mcp-runtime".to_owned(),
                        detail: format!("failed to start broker runtime executor: {err}"),
                    })?;
                executor.block_on(runtime.invoke(call))
            })
            .join()
            .map_err(|_| BrokerError::Transport {
                endpoint: "mcp-runtime".to_owned(),
                detail: "broker runtime executor thread panicked".to_owned(),
            })?
    })
}
