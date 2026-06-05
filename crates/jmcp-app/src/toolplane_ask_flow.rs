use chrono::Utc;
use jmcp_domain::{
    AskKind, AskRequest, AskResponse, CapabilityCard, RiskTier, SideEffectClass, ToolCallRequest,
    ToolObservation,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};

use super::support::{ask_answer_from_observations, ask_route, evidence};

impl AppState {
    pub fn ask(&self, request: AskRequest, forced_kind: Option<AskKind>) -> AppResult<AskResponse> {
        if request.question.trim().is_empty() {
            return Err(AppError::State("ask question must not be empty".to_owned()));
        }
        let kind = forced_kind.or(request.kind).unwrap_or(AskKind::General);
        let route = ask_route(kind, &request.question);
        let observations = self.ask_observations(&request, &route)?;
        let mut response_evidence = vec![evidence(
            "ask.route",
            &format!("jmcp://capability/{}", route.primary),
        )];
        for observation in &observations {
            response_evidence.push(evidence(
                "ask.observation",
                &format!("jmcp://tool-observation/{}", observation.id),
            ));
        }
        let response = AskResponse {
            id: Uuid::new_v4(),
            request,
            route: route.clone(),
            answer: ask_answer_from_observations(kind, &route, &observations),
            confidence: ask_confidence(&observations),
            observations,
            evidence: response_evidence,
            created_at: Utc::now(),
        };
        self.store
            .lock()
            .expect("store lock")
            .record_ask_response(&response)?;
        Ok(response)
    }

    fn ask_observations(
        &self,
        request: &AskRequest,
        route: &jmcp_domain::AskRoute,
    ) -> AppResult<Vec<ToolObservation>> {
        let mut capability_ids = Vec::new();
        push_unique(&mut capability_ids, route.primary.clone());
        for alternate in &route.alternates {
            push_unique(&mut capability_ids, alternate.clone());
        }
        let mut observations = Vec::new();
        for capability_id in capability_ids {
            let capability = match self.find_capability(&capability_id) {
                Ok(capability) => capability,
                Err(_) => continue,
            };
            let tool_request = ToolCallRequest {
                input: ask_tool_input(&capability.id, request),
                reason: Some(format!("ask evidence gather: {}", route.reason)),
                lease_holder: None,
                idempotency_key: Some(ask_idempotency_key(&capability.id, &request.question)),
                approval_work_order_id: None,
            };
            let observation = if ask_can_invoke(&capability) {
                self.call_tool(&capability.id, tool_request)?
            } else {
                self.dry_run_tool(&capability.id, tool_request)?
            };
            observations.push(observation);
        }
        Ok(observations)
    }
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if !values.iter().any(|existing| existing == &value) {
        values.push(value);
    }
}

fn ask_tool_input(capability_id: &str, request: &AskRequest) -> Value {
    match capability_id {
        "jmcp.memory.query" => json!({
            "query": request.question,
            "scope": request.subject,
            "limit": 8,
        }),
        "jmcp.plan.create" => json!({
            "title": "",
            "objective": request.question,
            "steps": [],
        }),
        "jmcp.process.observe" | "jmcp.agent.sessions" | "jmcp.kafka.outbox" => json!({}),
        "jeryu.codegraph.query"
        | "jeryu.code.symbols.search"
        | "jeryu.code.definition"
        | "jeryu.code.references"
        | "jeryu.code.impact"
        | "jeryu.code.crate.reverse_deps" => json!({
            "query": request.question,
            "subject": request.subject,
            "context": request.context,
        }),
        _ => json!({
            "question": request.question,
            "subject": request.subject,
            "context": request.context,
        }),
    }
}

fn ask_idempotency_key(capability_id: &str, question: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(capability_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(question.as_bytes());
    format!("ask:{}:{}", capability_id, hex::encode(hasher.finalize()))
}

fn ask_can_invoke(capability: &CapabilityCard) -> bool {
    capability.risk_tier == RiskTier::R0
        && capability.side_effects == SideEffectClass::ReadOnly
        && capability.id != "jmcp.capabilities.refresh"
        || live_research_enabled()
            && matches!(capability.id.as_str(), "jekko.reason" | "jekko.worker.run")
}

pub(super) fn live_research_enabled() -> bool {
    std::env::var("JMCP_ENABLE_LIVE_RESEARCH")
        .ok()
        .map(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false)
}

fn ask_confidence(observations: &[ToolObservation]) -> String {
    if observations
        .iter()
        .any(|observation| observation.status == jmcp_domain::ToolCallStatus::Completed)
    {
        "evidence-backed".to_owned()
    } else if observations
        .iter()
        .any(|observation| observation.status == jmcp_domain::ToolCallStatus::Failed)
    {
        "degraded-evidence".to_owned()
    } else {
        "routing-evidence-only".to_owned()
    }
}
