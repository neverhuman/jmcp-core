use jmcp_broker::JankuraiAudit;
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
            _ => runtime_not_wired(capability),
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
