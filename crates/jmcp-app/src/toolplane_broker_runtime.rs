use jmcp_broker::{BrokerError, McpCall, RuntimeOutcome};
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
    upstream_tool: &str,
    input: Value,
) -> BrokerExecution {
    let arguments = if input.is_object() || input.is_null() {
        input
    } else {
        json!({ "value": input })
    };
    let call = McpCall::new(upstream_tool, arguments);
    let runtime = state.runtime.clone();
    match invoke_runtime_blocking(runtime, call) {
        Ok(outcome) => BrokerExecution::from_runtime_outcome(&capability.id, outcome),
        Err(err) => runtime_unreachable(capability, upstream_tool, &err),
    }
}

/// Resolve a JMCP capability id to the upstream jeryu-mcp wire tool it brokers.
pub(super) fn mcp_upstream_tool(capability_id: &str) -> Option<&'static str> {
    match capability_id {
        "jeryu.system.snapshot" => Some("jeryu.get_system_snapshot"),
        _ => None,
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
