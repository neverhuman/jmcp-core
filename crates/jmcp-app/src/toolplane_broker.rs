use jmcp_broker::{BrokerError, JankuraiAudit, McpCall, RuntimeOutcome};
use jmcp_domain::{
    AskKind, AskRequest, CapabilityCard, Evidence, MemoryQuery, PlanRequest, ToolCallStatus,
};
use serde_json::{json, Value};
use std::path::Path;

use crate::AppState;

use super::support::{dry_run_output, evidence};

pub(super) struct BrokerExecution {
    pub(super) status: ToolCallStatus,
    pub(super) output: Value,
    pub(super) evidence: Vec<Evidence>,
    pub(super) redacted: bool,
    pub(super) diagnostic_class: Option<String>,
}

impl BrokerExecution {
    pub(super) fn dry_run(capability: &CapabilityCard) -> Self {
        Self {
            status: ToolCallStatus::DryRunReady,
            output: dry_run_output(capability),
            evidence: Vec::new(),
            redacted: true,
            diagnostic_class: None,
        }
    }

    pub(super) fn denied(capability: &CapabilityCard) -> Self {
        Self {
            status: ToolCallStatus::Denied,
            output: json!({
                "accepted": false,
                "reason": "capability requires JMCP lease or explicit approval before invocation",
                "riskTier": capability.risk_tier,
                "escalation": capability.escalation,
            }),
            evidence: vec![evidence("policy.gate", "jmcp://policy/escalation-model")],
            redacted: true,
            diagnostic_class: Some("approval_required".to_owned()),
        }
    }

    fn completed(output: Value, evidence: Vec<Evidence>) -> Self {
        Self {
            status: ToolCallStatus::Completed,
            output,
            evidence,
            redacted: false,
            diagnostic_class: None,
        }
    }

    /// Map a runtime [`RuntimeOutcome`] into the same `BrokerExecution` shape the
    /// internal providers produce. A provider-side tool failure (carried as a
    /// `diagnostic_class` on the outcome) is preserved as a `Failed` observation
    /// rather than reported as success.
    fn from_runtime_outcome(operation: &str, outcome: RuntimeOutcome) -> Self {
        match outcome.diagnostic_class {
            Some(diagnostic_class) => Self {
                status: ToolCallStatus::Failed,
                output: json!({
                    "accepted": false,
                    "operation": operation,
                    "runtime": "mcp",
                    "result": outcome.output,
                }),
                evidence: outcome.evidence,
                redacted: outcome.redacted,
                diagnostic_class: Some(diagnostic_class),
            },
            None => Self {
                status: ToolCallStatus::Completed,
                output: json!({
                    "accepted": true,
                    "operation": operation,
                    "runtime": "mcp",
                    "result": outcome.output,
                }),
                evidence: outcome.evidence,
                redacted: outcome.redacted,
                diagnostic_class: None,
            },
        }
    }

    fn failed(diagnostic_class: &str, output: Value, evidence: Vec<Evidence>) -> Self {
        Self {
            status: ToolCallStatus::Failed,
            output,
            evidence,
            redacted: true,
            diagnostic_class: Some(diagnostic_class.to_owned()),
        }
    }
}

impl AppState {
    pub(super) fn execute_tool_capability(
        &self,
        capability: &CapabilityCard,
        input: Value,
    ) -> BrokerExecution {
        match capability.id.as_str() {
            "jmcp.capabilities.refresh" => self.execute_capability_refresh(),
            "jmcp.memory.query" => self.execute_memory_query(input),
            "jmcp.process.observe" | "local.pty.observe" => self.execute_process_observe(),
            "jmcp.plan.create" => self.execute_plan_create(input),
            "jmcp.ask" => self.execute_ask(input, None),
            "jmcp.ask.code" => self.execute_ask(input, Some(AskKind::Code)),
            "veox.status" => execute_veox_status(),
            "jankurai.proof.audit" | "jankurai.risk.repair-plan" => {
                execute_jankurai_report(capability)
            }
            id => match mcp_upstream_tool(id) {
                Some(tool) => self.execute_mcp_capability(capability, tool, input),
                None => runtime_not_wired(capability),
            },
        }
    }

    /// Drive an external MCP-runtime capability: build an [`McpCall`] from the
    /// capability's upstream tool and the call input, invoke the injected
    /// runtime, and map the outcome into the internal `BrokerExecution` shape. A
    /// transport/JSON-RPC failure becomes a `Failed` observation with a concrete
    /// `runtime_unreachable` diagnostic — never synthetic success, never
    /// `runtime_not_wired`.
    fn execute_mcp_capability(
        &self,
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
        let runtime = self.runtime.clone();
        // The store mutex is not held here (the caller computes the execution
        // before re-locking to persist), so it is safe to drive the async
        // runtime to completion on a dedicated current-thread executor without
        // entangling the ambient request runtime.
        match invoke_runtime_blocking(runtime, call) {
            Ok(outcome) => BrokerExecution::from_runtime_outcome(&capability.id, outcome),
            Err(err) => runtime_unreachable(capability, upstream_tool, &err),
        }
    }

    fn execute_capability_refresh(&self) -> BrokerExecution {
        match self.refresh_capabilities() {
            Ok(cards) => BrokerExecution::completed(
                json!({
                    "accepted": true,
                    "operation": "capabilities.refresh",
                    "count": cards.len(),
                    "cards": cards,
                }),
                vec![evidence(
                    "capability.registry",
                    "jmcp://capabilities/refresh",
                )],
            ),
            Err(err) => provider_error("capabilities.refresh", err),
        }
    }

    fn execute_memory_query(&self, input: Value) -> BrokerExecution {
        let query = match memory_query_from_input(&input) {
            Ok(query) => query,
            Err(message) => return invalid_input("memory.query", message),
        };
        match self.search_memory(query.clone()) {
            Ok(records) => BrokerExecution::completed(
                json!({
                    "accepted": true,
                    "operation": "memory.query",
                    "query": query,
                    "count": records.len(),
                    "records": records,
                }),
                vec![evidence("memory.query", "jmcp://memory/query")],
            ),
            Err(err) => provider_error("memory.query", err),
        }
    }

    fn execute_process_observe(&self) -> BrokerExecution {
        match self.list_process_observations() {
            Ok(observations) => BrokerExecution::completed(
                json!({
                    "accepted": true,
                    "operation": "process.observe",
                    "count": observations.len(),
                    "observations": observations,
                }),
                vec![evidence(
                    "process.observation",
                    "jmcp://process/observations",
                )],
            ),
            Err(err) => provider_error("process.observe", err),
        }
    }

    fn execute_plan_create(&self, input: Value) -> BrokerExecution {
        let request = match serde_json::from_value::<PlanRequest>(input) {
            Ok(request) => request,
            Err(err) => {
                return invalid_input("plan.create", format!("invalid PlanRequest: {err}"));
            }
        };
        match self.create_plan(request) {
            Ok(plan) => BrokerExecution::completed(
                json!({
                    "accepted": true,
                    "operation": "plan.create",
                    "plan": plan,
                }),
                vec![evidence("plan.created", "jmcp://plans/local")],
            ),
            Err(err) => provider_error("plan.create", err),
        }
    }

    fn execute_ask(&self, input: Value, forced_kind: Option<AskKind>) -> BrokerExecution {
        let mut request = match serde_json::from_value::<AskRequest>(input) {
            Ok(request) => request,
            Err(err) => return invalid_input("ask", format!("invalid AskRequest: {err}")),
        };
        if let Some(kind) = forced_kind {
            request.kind = Some(kind);
        }
        match self.ask(request, forced_kind) {
            Ok(response) => BrokerExecution::completed(
                json!({
                    "accepted": true,
                    "operation": "ask",
                    "response": response,
                }),
                vec![evidence("ask.response", "jmcp://ask")],
            ),
            Err(err) => provider_error("ask", err),
        }
    }
}

fn execute_veox_status() -> BrokerExecution {
    let root = Path::new("/home/ubuntu/veox-split");
    let entries = std::fs::read_dir(root)
        .map(|entries| {
            entries
                .filter_map(|entry| {
                    entry
                        .ok()
                        .and_then(|entry| entry.file_name().into_string().ok())
                })
                .take(20)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    BrokerExecution::completed(
        json!({
            "accepted": true,
            "operation": "veox.status",
            "root": root.display().to_string(),
            "available": root.exists(),
            "readable": root.is_dir(),
            "entries": entries,
        }),
        vec![evidence("veox.status", "jmcp://veox/status")],
    )
}

fn execute_jankurai_report(capability: &CapabilityCard) -> BrokerExecution {
    let report_path = Path::new("target/jankurai/repo-score.json");
    let bytes = match std::fs::read(report_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            return BrokerExecution::failed(
                "artifact_missing",
                json!({
                    "accepted": false,
                    "operation": capability.id,
                    "report": report_path.display().to_string(),
                    "reason": format!("Jankurai report artifact is unavailable: {err}"),
                }),
                vec![evidence(
                    "jankurai.report.missing",
                    "jmcp://jankurai/report",
                )],
            );
        }
    };
    match JankuraiAudit::from_report_bytes(&report_path.display().to_string(), &bytes) {
        Ok(audit) => BrokerExecution::completed(
            json!({
                "accepted": true,
                "operation": capability.id,
                "report": report_path.display().to_string(),
                "score": audit.score,
                "rawScore": audit.raw_score,
                "capCount": audit.cap_count(),
                "findingCount": audit.findings.len(),
                "hardFinding": audit.has_hard_finding(),
                "decision": audit.decision,
            }),
            vec![evidence("jankurai.report", "jmcp://jankurai/report")],
        ),
        Err(err) => BrokerExecution::failed(
            "artifact_malformed",
            json!({
                "accepted": false,
                "operation": capability.id,
                "report": report_path.display().to_string(),
                "reason": err.to_string(),
            }),
            vec![evidence(
                "jankurai.report.malformed",
                "jmcp://jankurai/report",
            )],
        ),
    }
}

fn runtime_not_wired(capability: &CapabilityCard) -> BrokerExecution {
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

/// Resolve a JMCP capability id to the upstream jeryu-mcp wire tool it brokers,
/// or `None` when the capability has no MCP runtime mapping (and so still falls
/// through to [`runtime_not_wired`]).
fn mcp_upstream_tool(capability_id: &str) -> Option<&'static str> {
    match capability_id {
        "jeryu.system.snapshot" => Some("jeryu.get_system_snapshot"),
        _ => None,
    }
}

/// An MCP runtime that could not be reached, timed out, returned a non-success
/// HTTP status, or answered with a JSON-RPC error. This is a concrete failure —
/// not synthetic success and not `runtime_not_wired`.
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

/// Drive the async [`jmcp_broker::ToolRuntime::invoke`] to completion from a
/// synchronous broker call. The future runs on a dedicated current-thread
/// executor inside its own thread so it neither requires nor disturbs the
/// ambient request runtime, and the store mutex is never held across it (the
/// caller persists only after this returns).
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

fn memory_query_from_input(input: &Value) -> Result<MemoryQuery, String> {
    let mut query = serde_json::from_value::<MemoryQuery>(input.clone()).unwrap_or_default();
    if query.query.trim().is_empty() {
        query.query = first_string(
            input,
            &["query", "question", "objective", "subject", "title"],
        )
        .unwrap_or_default();
    }
    if query.scope.is_none() {
        query.scope = first_string(input, &["scope"]);
    }
    if query.limit.is_none() {
        query.limit = input
            .get("limit")
            .and_then(|value| value.as_u64())
            .and_then(|value| usize::try_from(value).ok());
    }
    query.query = query.query.trim().to_owned();
    if query.query.is_empty() {
        return Err(
            "memory query requires query, question, objective, subject, or title".to_owned(),
        );
    }
    Ok(query)
}

fn first_string(input: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        input
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    })
}

fn invalid_input(operation: &str, message: String) -> BrokerExecution {
    BrokerExecution::failed(
        "invalid_input",
        json!({
            "accepted": false,
            "operation": operation,
            "reason": message,
        }),
        vec![evidence("broker.invalid_input", "jmcp://broker/input")],
    )
}

fn provider_error(operation: &str, err: impl std::fmt::Display) -> BrokerExecution {
    BrokerExecution::failed(
        "provider_error",
        json!({
            "accepted": false,
            "operation": operation,
            "reason": err.to_string(),
        }),
        vec![evidence("broker.provider_error", "jmcp://broker/provider")],
    )
}
