use chrono::Utc;
use jmcp_domain::{
    AskKind, AskRequest, AskResponse, CapabilityCard, PlanDAG, PlanRequest, ProcessObservation,
    SideEffectClass, ToolCallMode, ToolCallPlan, ToolCallRequest, ToolObservation,
};
use serde_json::{json, Value};
use std::time::Duration;
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};
#[path = "toolplane_broker.rs"]
mod broker;
#[cfg(test)]
#[path = "toolplane_broker_tests.rs"]
mod broker_tests;
#[cfg(test)]
#[path = "toolplane_conformance_tests.rs"]
mod conformance_tests;
#[path = "toolplane_execution.rs"]
mod execution;
#[cfg(test)]
#[path = "toolplane_execution_tests.rs"]
mod execution_tests;
#[path = "toolplane_memory.rs"]
mod memory;
#[cfg(test)]
#[path = "toolplane_memory_tests.rs"]
mod memory_tests;
#[path = "toolplane_planner.rs"]
mod planner;
#[path = "toolplane_stream.rs"]
mod stream;
#[path = "toolplane_support.rs"]
mod support;
#[path = "toolplane_veox.rs"]
mod veox;
use planner::build_plan_dag;
use stream::{plan_stream_events_from_parts, tuple_events};
use support::*;

/// Environment variable holding the jeryu-mcp base URL.
const JERYU_MCP_ADDR_ENV: &str = "JMCP_JERYU_MCP_ADDR";
/// Loopback default when [`JERYU_MCP_ADDR_ENV`] is unset.
const JERYU_MCP_ADDR_DEFAULT: &str = "http://127.0.0.1:9778";
/// Environment variable holding the jeryu-mcp bearer token (never logged).
const JERYU_MCP_BEARER_ENV: &str = "JMCP_JERYU_MCP_TOKEN";
/// Protocol version the session-based jeryu-mcp dialect negotiates.
const JERYU_MCP_PROTOCOL: &str = "2025-11-25";
/// Bound connection establishment to keep black-holed MCP endpoints fail-closed.
const JERYU_MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Bound the full request so broker calls cannot hang indefinitely.
const JERYU_MCP_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The production MCP runtime for the loopback jeryu-mcp endpoint.
///
/// The base URL is read from `JMCP_JERYU_MCP_ADDR` (default
/// `http://127.0.0.1:9778`); the bearer token is read at call time from
/// `JMCP_JERYU_MCP_TOKEN` and is carried only as an `Authorization` header — it
/// is never logged. Tests inject a canned runtime via [`AppState::with_runtime`]
/// instead of touching this default.
pub(crate) fn default_jeryu_mcp_runtime() -> jmcp_broker::McpRuntime {
    let url = std::env::var(JERYU_MCP_ADDR_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| JERYU_MCP_ADDR_DEFAULT.to_owned());
    let endpoint = jmcp_broker::McpEndpoint {
        name: "jeryu-mcp".to_owned(),
        url,
        requires_session: true,
        protocol_version: JERYU_MCP_PROTOCOL.to_owned(),
        bearer_env: Some(JERYU_MCP_BEARER_ENV.to_owned()),
    };
    let http = reqwest::Client::builder()
        .connect_timeout(JERYU_MCP_CONNECT_TIMEOUT)
        .timeout(JERYU_MCP_REQUEST_TIMEOUT)
        .build()
        .expect("jeryu-mcp http client configuration is valid");
    let transport = std::sync::Arc::new(jmcp_broker::mcp::ReqwestTransport::new(
        http,
        endpoint.name.clone(),
    ));
    jmcp_broker::McpRuntime::new(endpoint, transport)
}

#[derive(Clone, Debug)]
struct PlanAssociation {
    plan_id: Uuid,
    node_id: String,
}

impl AppState {
    pub fn list_capabilities(&self) -> AppResult<Vec<CapabilityCard>> {
        let mut cards = builtin_capabilities();
        let stored = self
            .store
            .lock()
            .expect("store lock")
            .list_capability_cards()?;
        for card in stored {
            merge_capability(&mut cards, card);
        }
        for card in self.zyal_manifest_capabilities()? {
            merge_capability(&mut cards, card);
        }
        Ok(cards)
    }

    pub fn refresh_capabilities(&self) -> AppResult<Vec<CapabilityCard>> {
        let cards = builtin_capabilities();
        let store = self.store.lock().expect("store lock");
        for card in &cards {
            store.record_capability_card(card)?;
        }
        Ok(cards)
    }

    pub fn dry_run_tool(
        &self,
        capability_id: &str,
        request: ToolCallRequest,
    ) -> AppResult<ToolObservation> {
        self.broker_tool_call(capability_id, request, ToolCallMode::DryRun)
    }

    pub fn call_tool(
        &self,
        capability_id: &str,
        request: ToolCallRequest,
    ) -> AppResult<ToolObservation> {
        self.broker_tool_call(capability_id, request, ToolCallMode::Invoke)
    }

    pub fn tool_calls(&self) -> AppResult<Value> {
        let store = self.store.lock().expect("store lock");
        Ok(json!({
            "plans": store.list_tool_call_plans()?,
            "observations": store.list_tool_observations()?,
            "escalations": store.list_escalation_packets()?,
        }))
    }

    pub fn ask(&self, request: AskRequest, forced_kind: Option<AskKind>) -> AppResult<AskResponse> {
        if request.question.trim().is_empty() {
            return Err(AppError::State("ask question must not be empty".to_owned()));
        }
        let kind = forced_kind.or(request.kind).unwrap_or(AskKind::General);
        let route = ask_route(kind, &request.question);
        let observation = self.dry_run_tool(
            &route.primary,
            ToolCallRequest {
                input: json!({
                    "question": request.question,
                    "subject": request.subject,
                    "context": request.context,
                }),
                reason: Some("ask route proof".to_owned()),
                lease_holder: None,
                idempotency_key: None,
            },
        )?;
        let evidence = vec![evidence(
            "ask.route",
            &format!("jmcp://capability/{}", route.primary),
        )];
        let response = AskResponse {
            id: Uuid::new_v4(),
            request,
            route: route.clone(),
            answer: ask_answer(kind, &route),
            confidence: "routing-evidence-only".to_owned(),
            observations: vec![observation],
            evidence,
            created_at: Utc::now(),
        };
        self.store
            .lock()
            .expect("store lock")
            .record_ask_response(&response)?;
        Ok(response)
    }

    pub fn list_plans(&self) -> AppResult<Vec<PlanDAG>> {
        Ok(self.store.lock().expect("store lock").list_plan_dags()?)
    }

    pub fn plan_stream_events(&self, id: Uuid) -> AppResult<Vec<(String, Value)>> {
        let store = self.store.lock().expect("store lock");
        let plan = store
            .get_plan_dag(id)?
            .ok_or_else(|| AppError::State(format!("plan not found: {id}")))?;
        let observations = store.list_tool_observations()?;
        let escalations = store.list_escalation_packets()?;
        Ok(tuple_events(plan_stream_events_from_parts(
            &plan,
            &observations,
            &escalations,
        )))
    }

    pub fn create_plan(&self, request: PlanRequest) -> AppResult<PlanDAG> {
        let capabilities = self.list_capabilities()?;
        let plan = build_plan_dag(request, &capabilities)?;
        self.store
            .lock()
            .expect("store lock")
            .record_plan_dag(&plan)?;
        Ok(plan)
    }

    pub fn zyal_status(&self) -> AppResult<Value> {
        let zyal_orders = self
            .list_work_orders()?
            .into_iter()
            .filter(|work_order| work_order.task.kind == "zyal.run")
            .collect::<Vec<_>>();
        Ok(json!({
            "capability": self.find_capability("zyal.run")?,
            "openWorkOrders": zyal_orders,
            "status": "brokered",
        }))
    }

    pub fn list_process_observations(&self) -> AppResult<Vec<ProcessObservation>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_process_observations()?)
    }

    pub fn record_process_observation(
        &self,
        observation: &ProcessObservation,
    ) -> AppResult<ProcessObservation> {
        self.store
            .lock()
            .expect("store lock")
            .record_process_observation(observation)?;
        Ok(observation.clone())
    }

    fn broker_tool_call(
        &self,
        capability_id: &str,
        request: ToolCallRequest,
        mode: ToolCallMode,
    ) -> AppResult<ToolObservation> {
        self.broker_tool_call_with_plan(capability_id, request, mode, None)
    }

    fn broker_tool_call_with_plan(
        &self,
        capability_id: &str,
        request: ToolCallRequest,
        mode: ToolCallMode,
        association: Option<PlanAssociation>,
    ) -> AppResult<ToolObservation> {
        let capability = self.find_capability(capability_id)?;
        if mode == ToolCallMode::Invoke {
            if let Some(observation) = self.prior_tool_observation_for_idempotency(
                capability_id,
                mode,
                request.idempotency_key.as_deref(),
            )? {
                return Ok(observation);
            }
        }
        let denied = mode == ToolCallMode::Invoke && !capability.risk_tier.auto_allowed();
        let execution = match (mode, denied) {
            (ToolCallMode::DryRun, _) => broker::BrokerExecution::dry_run(&capability),
            (ToolCallMode::Invoke, true) => broker::BrokerExecution::denied(&capability),
            (ToolCallMode::Invoke, false) => {
                self.execute_tool_capability(&capability, request.input.clone())
            }
        };
        let plan = ToolCallPlan {
            id: Uuid::new_v4(),
            capability_id: capability.id.clone(),
            mode,
            input: request.input.clone(),
            risk_tier: capability.risk_tier,
            requires_approval: capability.risk_tier.requires_approval_gate(),
            lease_required: capability.risk_tier.requires_lease(),
            replay_safe: mode == ToolCallMode::DryRun
                || capability.side_effects == SideEffectClass::ReadOnly,
            idempotency_key: request.idempotency_key,
            plan_id: association.as_ref().map(|association| association.plan_id),
            plan_node_id: association
                .as_ref()
                .map(|association| association.node_id.clone()),
            status: execution.status,
            created_at: Utc::now(),
        };
        let mut output = execution.output;
        if let Some(reason) = request.reason {
            output["requestReason"] = json!(reason);
        }
        let mut observation_evidence = vec![evidence(
            "capability.card",
            &format!("jmcp://capability/{}", capability.id),
        )];
        observation_evidence.extend(execution.evidence);
        let observation = ToolObservation {
            id: Uuid::new_v4(),
            call_id: plan.id,
            capability_id: capability.id.clone(),
            mode,
            status: execution.status,
            output,
            evidence: observation_evidence,
            redacted: execution.redacted,
            replay_safe: plan.replay_safe,
            diagnostic_class: execution.diagnostic_class,
            plan_id: plan.plan_id,
            plan_node_id: plan.plan_node_id.clone(),
            observed_at: Utc::now(),
        };
        let store = self.store.lock().expect("store lock");
        store.record_tool_call_plan(&plan)?;
        store.record_tool_observation(&observation)?;
        if denied {
            store.record_escalation_packet(&escalation_for(
                capability.risk_tier,
                "Tool invocation denied by broker policy",
                format!("{} requires approval before invocation", capability.id),
            ))?;
        }
        Ok(observation)
    }

    fn prior_tool_observation_for_idempotency(
        &self,
        capability_id: &str,
        mode: ToolCallMode,
        idempotency_key: Option<&str>,
    ) -> AppResult<Option<ToolObservation>> {
        let Some(idempotency_key) = idempotency_key.filter(|key| !key.is_empty()) else {
            return Ok(None);
        };
        let store = self.store.lock().expect("store lock");
        let plans = store.list_tool_call_plans()?;
        let observations = store.list_tool_observations()?;
        for plan in plans {
            if plan.capability_id == capability_id
                && plan.mode == mode
                && plan.idempotency_key.as_deref() == Some(idempotency_key)
            {
                if let Some(observation) = observations
                    .iter()
                    .find(|observation| observation.call_id == plan.id)
                {
                    return Ok(Some(observation.clone()));
                }
            }
        }
        Ok(None)
    }

    fn find_capability(&self, capability_id: &str) -> AppResult<CapabilityCard> {
        self.list_capabilities()?
            .into_iter()
            .find(|card| card.id == capability_id)
            .ok_or_else(|| AppError::State(format!("unknown capability: {capability_id}")))
    }
}
