use jmcp_domain::{
    AgentSession, AgentSessionFrame, AskResponse, CapabilityCard, PlanDAG, PlanRequest,
    ProcessObservation,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};
#[path = "toolplane_approval.rs"]
mod approval;
#[path = "toolplane_ask_flow.rs"]
mod ask_flow;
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
#[path = "toolplane_discovery.rs"]
mod discovery;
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
use ask_flow::live_research_enabled;
use planner::build_plan_dag;
pub(crate) use runtime::{default_jeryu_mcp_runtime, default_jnoccio_mcp_runtime};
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
        let mut cards = builtin_capabilities();
        for card in self.zyal_manifest_capabilities()? {
            merge_capability(&mut cards, card);
        }
        for card in self.discovered_mcp_capabilities() {
            merge_capability(&mut cards, card);
        }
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

    pub fn list_agent_sessions(&self) -> AppResult<Vec<AgentSession>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_agent_sessions()?)
    }

    pub fn record_agent_session(&self, session: &AgentSession) -> AppResult<AgentSession> {
        self.store
            .lock()
            .expect("store lock")
            .record_agent_session(session)?;
        Ok(session.clone())
    }

    pub fn record_agent_session_frame(
        &self,
        frame: &AgentSessionFrame,
    ) -> AppResult<AgentSessionFrame> {
        let store = self.store.lock().expect("store lock");
        if store.get_agent_session(frame.session_id)?.is_none() {
            return Err(AppError::State(format!(
                "agent session not found: {}",
                frame.session_id
            )));
        }
        store.record_agent_session_frame(frame)?;
        Ok(frame.clone())
    }

    pub fn agent_session_stream_events(&self, id: Uuid) -> AppResult<Vec<(String, Value)>> {
        let store = self.store.lock().expect("store lock");
        let session = store
            .get_agent_session(id)?
            .ok_or_else(|| AppError::State(format!("agent session not found: {id}")))?;
        let frames = store.list_agent_session_frames(id)?;
        let mut events = vec![("jmcp.agent.session.snapshot".to_owned(), json!(session))];
        for frame in frames {
            events.push(("jmcp.agent.session.frame".to_owned(), json!(frame)));
        }
        events.push((
            "jmcp.agent.session.terminal".to_owned(),
            json!({
                "sessionId": session.id,
                "status": session.status,
            }),
        ));
        Ok(events)
    }
}
