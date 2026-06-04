use chrono::Utc;
use jmcp_domain::{
    AskKind, AskRequest, AskResponse, CapabilityCard, PlanDAG, PlanRequest, ProcessObservation,
    ToolCallRequest,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};
#[path = "toolplane_approval.rs"]
mod approval;
#[path = "toolplane_broker.rs"]
mod broker;
#[cfg(test)]
#[path = "toolplane_broker_tests.rs"]
mod broker_tests;
#[path = "toolplane_calls.rs"]
mod calls;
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
#[path = "toolplane_redaction.rs"]
mod redaction;
#[path = "toolplane_runtime.rs"]
mod runtime;
#[path = "toolplane_stream.rs"]
mod stream;
#[path = "toolplane_support.rs"]
mod support;
#[path = "toolplane_veox.rs"]
mod veox;
use planner::build_plan_dag;
pub(crate) use runtime::default_jeryu_mcp_runtime;
use stream::{plan_stream_events_from_parts, tuple_events};
use support::*;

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

    pub fn record_capability_card(&self, card: CapabilityCard) -> AppResult<CapabilityCard> {
        self.store
            .lock()
            .expect("store lock")
            .record_capability_card(&card)?;
        Ok(card)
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
                approval_work_order_id: None,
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

    pub fn list_ask_responses(&self) -> AppResult<Vec<AskResponse>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_ask_responses()?)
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
}
