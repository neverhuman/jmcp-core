use jmcp_broker::RuntimeOutcome;
use jmcp_domain::{AskKind, AskRequest, CapabilityCard, Evidence, PlanRequest, ToolCallStatus};
use serde_json::{json, Value};

use crate::AppState;

use super::support::{dry_run_output, evidence};
use super::veox::{execute_veox_results, execute_veox_status};

#[path = "toolplane_broker_jankurai.rs"]
mod jankurai_report;
#[path = "toolplane_broker_runtime.rs"]
mod runtime;
#[path = "toolplane_broker_support.rs"]
mod support;

use jankurai_report::execute_jankurai_report;
use runtime::{execute_mcp_capability, mcp_upstream_tool, runtime_not_wired};
use support::{invalid_input, memory_query_from_input, provider_error};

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
        Self::denied_for(
            capability,
            "capability requires JMCP lease or explicit approval before invocation",
            "approval_required",
        )
    }

    pub(super) fn denied_for(
        capability: &CapabilityCard,
        reason: impl Into<String>,
        diagnostic_class: impl Into<String>,
    ) -> Self {
        Self {
            status: ToolCallStatus::Denied,
            output: json!({
                "accepted": false,
                "reason": reason.into(),
                "riskTier": capability.risk_tier,
                "escalation": capability.escalation,
            }),
            evidence: vec![evidence("policy.gate", "jmcp://policy/escalation-model")],
            redacted: true,
            diagnostic_class: Some(diagnostic_class.into()),
        }
    }

    pub(super) fn completed(output: Value, evidence: Vec<Evidence>) -> Self {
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
    ///
    /// A misbehaving upstream can reflect the Authorization bearer back into its
    /// own output. Before the output is wrapped into an observation (and later
    /// persisted), it is scrubbed: any string equal to the resolved bearer token
    /// or carrying a `Bearer ` prefix is replaced with `<redacted>` so a leaked
    /// credential never lands in the store.
    fn from_runtime_outcome(operation: &str, outcome: RuntimeOutcome) -> Self {
        let mut outcome = outcome;
        scrub_runtime_output(&mut outcome.output, resolved_bearer().as_deref());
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

/// Marker substituted for any credential value scrubbed out of runtime output.
const REDACTED_MARKER: &str = "<redacted>";
/// `Authorization: Bearer ...` prefix used to detect reflected bearer tokens.
const BEARER_PREFIX: &str = "Bearer ";
/// Environment variable holding the jeryu-mcp bearer token (mirrors the value the
/// broker resolves so a reflected token can be matched exactly, not just by shape).
const JERYU_MCP_BEARER_ENV: &str = "JMCP_JERYU_MCP_TOKEN";

/// Resolve the bearer token the broker would attach, if one is configured.
///
/// Returns `None` when the variable is unset or empty; callers then rely on
/// prefix-based scrubbing only.
fn resolved_bearer() -> Option<String> {
    match std::env::var(JERYU_MCP_BEARER_ENV) {
        Ok(value) if !value.is_empty() => Some(value),
        _ => None,
    }
}

/// Recursively scrub credential material from runtime output before it is wrapped
/// into a persisted observation.
///
/// Every string that equals the resolved bearer token, or that carries a
/// `Bearer ` prefix, is replaced with `<redacted>`. Object keys are left intact;
/// only values are inspected.
fn scrub_runtime_output(value: &mut Value, bearer: Option<&str>) {
    match value {
        Value::String(text) => {
            if is_secret_value(text, bearer) {
                *text = REDACTED_MARKER.to_owned();
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_runtime_output(item, bearer);
            }
        }
        Value::Object(map) => {
            for entry in map.values_mut() {
                scrub_runtime_output(entry, bearer);
            }
        }
        _ => {}
    }
}

/// Whether `text` should be redacted: it either equals the resolved bearer token
/// or is shaped like an `Authorization: Bearer <token>` value.
fn is_secret_value(text: &str, bearer: Option<&str>) -> bool {
    if let Some(bearer) = bearer {
        if text == bearer {
            return true;
        }
    }
    text.starts_with(BEARER_PREFIX)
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
            "veox.results" => execute_veox_results(),
            "jankurai.proof.audit" | "jankurai.risk.repair-plan" => {
                execute_jankurai_report(capability)
            }
            id => match mcp_upstream_tool(id) {
                Some(tool) => execute_mcp_capability(self, capability, tool, input),
                None => runtime_not_wired(capability),
            },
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
