use jmcp_domain::{AskKind, AskRequest, CapabilityCard, PlanRequest};
use serde_json::{json, Value};

use crate::AppState;

use super::support::evidence;
use super::veox::{execute_veox_results, execute_veox_status};

#[path = "toolplane_broker_execution.rs"]
mod execution;
#[path = "toolplane_broker_jankurai.rs"]
mod jankurai_report;
#[path = "toolplane_broker_redaction.rs"]
mod redaction;
#[path = "toolplane_broker_runtime.rs"]
mod runtime;
#[path = "toolplane_broker_support.rs"]
mod support;

pub(super) use execution::BrokerExecution;
use jankurai_report::{execute_jankurai_cli_surface, execute_jankurai_report};
use runtime::{execute_mcp_capability, mcp_upstream_tool, runtime_not_wired};
use support::{invalid_input, memory_query_from_input, provider_error};

impl AppState {
    pub(super) fn execute_tool_capability(
        &self,
        capability: &CapabilityCard,
        input: Value,
    ) -> BrokerExecution {
        match capability.id.as_str() {
            "jmcp.capabilities.refresh" => self.execute_capability_refresh(),
            "jmcp.memory.query" => self.execute_memory_query(input),
            "jmcp.memory.validate" => self.execute_memory_validate(input),
            "jmcp.agent.sessions" => self.execute_agent_sessions(),
            "jmcp.kafka.outbox" => self.execute_kafka_outbox(),
            "jmcp.process.observe" | "local.pty.observe" => self.execute_process_observe(),
            "jmcp.plan.create" => self.execute_plan_create(input),
            "jmcp.ask" => self.execute_ask(input, None),
            "jmcp.ask.code" => self.execute_ask(input, Some(AskKind::Code)),
            "veox.status" => execute_veox_status(),
            "veox.results" => execute_veox_results(),
            "jankurai.proof.audit" | "jankurai.risk.repair-plan" => {
                execute_jankurai_report(capability)
            }
            "jankurai.rules.list"
            | "jankurai.lane.list"
            | "jankurai.security.audit"
            | "jankurai.coverage.audit" => execute_jankurai_cli_surface(capability),
            id if capability.provider == "jekko"
                && !super::live_research_enabled()
                && (id == "jekko.reason" || id.contains("worker")) =>
            {
                BrokerExecution::denied_for(
                    capability,
                    "live Jekko/Jnoccio research is disabled; set JMCP_ENABLE_LIVE_RESEARCH=1 to allow this read-only worker call",
                    "live_research_disabled",
                )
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

    fn execute_memory_validate(&self, input: Value) -> BrokerExecution {
        BrokerExecution::completed(
            json!({
                "accepted": true,
                "operation": "memory.validate",
                "input": input,
                "promotionAuthority": "jmcp",
                "checks": [
                    "source-evidence-present",
                    "quarantine-before-promotion",
                    "jeryu-code-facts-before-code-memory",
                    "jankurai-proof-before-standards-memory"
                ],
                "directPromotionAllowed": false
            }),
            vec![evidence("memory.validation.policy", "jmcp://memory/policy")],
        )
    }

    fn execute_agent_sessions(&self) -> BrokerExecution {
        match self.list_agent_sessions() {
            Ok(sessions) => BrokerExecution::completed(
                json!({
                    "accepted": true,
                    "operation": "agent.sessions",
                    "count": sessions.len(),
                    "sessions": sessions,
                }),
                vec![evidence("agent.sessions", "jmcp://agent-sessions")],
            ),
            Err(err) => provider_error("agent.sessions", err),
        }
    }

    fn execute_kafka_outbox(&self) -> BrokerExecution {
        let brokers = std::env::var("JMCP_KAFKA_BROKERS")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let topic_prefix = std::env::var("JMCP_KAFKA_TOPIC_PREFIX")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "jmcp".to_owned());
        BrokerExecution::completed(
            json!({
                "accepted": true,
                "operation": "kafka.outbox",
                "configured": brokers.is_some(),
                "brokers": brokers.as_deref().map(|_| "<configured>"),
                "topicPrefix": topic_prefix,
                "sourceOfTruth": "sqlite-event-log",
                "bridgeMode": "optional-redacted-mirror",
                "topics": [
                    "jmcp.events",
                    "jmcp.agent.sessions",
                    "jmcp.tool.calls",
                    "jmcp.process.observations",
                    "jmcp.memory.events"
                ]
            }),
            vec![evidence("kafka.outbox.policy", "jmcp://kafka/outbox")],
        )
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
