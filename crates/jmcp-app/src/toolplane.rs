use chrono::{Duration, Utc};
use jmcp_domain::{
    AskKind, AskRequest, AskResponse, CapabilityCard, MemoryPromotionState, MemoryProposal,
    MemoryQuery, MemoryRecord, PlanDAG, PlanRequest, PlanStatus, PlanStepStatus,
    ProcessObservation, SideEffectClass, ToolCallMode, ToolCallPlan, ToolCallRequest,
    ToolCallStatus, ToolObservation,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};
#[path = "toolplane_planner.rs"]
mod planner;
#[path = "toolplane_support.rs"]
mod support;
use planner::build_plan_dag;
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

    pub fn create_plan(&self, request: PlanRequest) -> AppResult<PlanDAG> {
        let capabilities = self.list_capabilities()?;
        let plan = build_plan_dag(request, &capabilities)?;
        self.store
            .lock()
            .expect("store lock")
            .record_plan_dag(&plan)?;
        Ok(plan)
    }

    pub fn execute_plan(&self, id: Uuid) -> AppResult<PlanDAG> {
        let mut plan = self
            .store
            .lock()
            .expect("store lock")
            .get_plan_dag(id)?
            .ok_or_else(|| AppError::State(format!("plan not found: {id}")))?;
        if plan.risk_tier.requires_lease() || plan.risk_tier.requires_approval_gate() {
            plan.status = PlanStatus::Denied;
            plan.updated_at = Utc::now();
            for node in &mut plan.nodes {
                node.status = PlanStepStatus::Blocked;
            }
            let packet = escalation_for(
                plan.risk_tier,
                "Plan execution requires a lease or approval gate",
                format!("Plan {} cannot execute automatically", plan.id),
            );
            let store = self.store.lock().expect("store lock");
            store.record_plan_dag(&plan)?;
            store.record_escalation_packet(&packet)?;
            return Ok(plan);
        }
        plan.status = PlanStatus::Completed;
        plan.updated_at = Utc::now();
        for node in &mut plan.nodes {
            node.status = PlanStepStatus::Completed;
        }
        plan.evidence.push(evidence(
            "plan.executed",
            &format!("jmcp://plan/{id}/executed"),
        ));
        self.store
            .lock()
            .expect("store lock")
            .record_plan_dag(&plan)?;
        Ok(plan)
    }

    pub fn cancel_plan(&self, id: Uuid) -> AppResult<PlanDAG> {
        let mut plan = self
            .store
            .lock()
            .expect("store lock")
            .get_plan_dag(id)?
            .ok_or_else(|| AppError::State(format!("plan not found: {id}")))?;
        plan.status = PlanStatus::Cancelled;
        plan.updated_at = Utc::now();
        for node in &mut plan.nodes {
            if matches!(node.status, PlanStepStatus::Pending | PlanStepStatus::Ready) {
                node.status = PlanStepStatus::Cancelled;
            }
        }
        self.store
            .lock()
            .expect("store lock")
            .record_plan_dag(&plan)?;
        Ok(plan)
    }

    pub fn query_memory(&self, query: MemoryQuery) -> AppResult<Vec<MemoryRecord>> {
        let needle = query.query.to_lowercase();
        let limit = query.limit.unwrap_or(50).min(100);
        Ok(self
            .memory_records()?
            .into_iter()
            .filter(|record| {
                let text_match = needle.is_empty()
                    || record.lesson.to_lowercase().contains(&needle)
                    || record.scope.to_lowercase().contains(&needle);
                let scope_match = query
                    .scope
                    .as_ref()
                    .map(|scope| record.scope == *scope)
                    .unwrap_or(true);
                let state_match = query.states.is_empty() || query.states.contains(&record.state);
                text_match && scope_match && state_match
            })
            .take(limit)
            .collect())
    }

    pub fn propose_memory(&self, proposal: MemoryProposal) -> AppResult<MemoryProposal> {
        if proposal.source_evidence.is_empty() {
            return Err(AppError::State(
                "memory proposals require source evidence".to_owned(),
            ));
        }
        let record = MemoryRecord {
            id: proposal.id,
            lesson: proposal.lesson.clone(),
            scope: proposal.scope.clone(),
            source_evidence: proposal.source_evidence.clone(),
            freshness: "proposed".to_owned(),
            counterexamples: Vec::new(),
            poisoning_checks: vec![
                "evidence-present".to_owned(),
                "awaiting-contradiction-check".to_owned(),
            ],
            promotion_policy: "JMCP promotion authority; Jekko/ZYAL may compact but cannot promote"
                .to_owned(),
            state: MemoryPromotionState::Proposed,
            expires_at: Some(Utc::now() + Duration::days(14)),
            created_at: proposal.created_at,
            updated_at: Utc::now(),
        };
        let store = self.store.lock().expect("store lock");
        store.record_memory_proposal(&proposal)?;
        store.record_memory_record(&record)?;
        Ok(proposal)
    }

    pub fn list_memory_proposals(&self) -> AppResult<Vec<MemoryProposal>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_memory_proposals()?)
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
        let capability = self.find_capability(capability_id)?;
        let denied = mode == ToolCallMode::Invoke && !capability.risk_tier.auto_allowed();
        let status = match (mode, denied) {
            (ToolCallMode::DryRun, _) => ToolCallStatus::DryRunReady,
            (ToolCallMode::Invoke, true) => ToolCallStatus::Denied,
            (ToolCallMode::Invoke, false) => ToolCallStatus::Completed,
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
            plan_id: None,
            plan_node_id: None,
            status,
            created_at: Utc::now(),
        };
        let mut output = match mode {
            ToolCallMode::DryRun => dry_run_output(&capability),
            ToolCallMode::Invoke if denied => json!({
                "accepted": false,
                "reason": "capability requires JMCP lease or explicit approval before invocation",
                "riskTier": capability.risk_tier,
                "escalation": capability.escalation,
            }),
            ToolCallMode::Invoke => invoke_output(&capability, request.input),
        };
        if let Some(reason) = request.reason {
            output["requestReason"] = json!(reason);
        }
        let observation = ToolObservation {
            id: Uuid::new_v4(),
            call_id: plan.id,
            capability_id: capability.id.clone(),
            mode,
            status,
            output,
            evidence: vec![evidence(
                "capability.card",
                &format!("jmcp://capability/{}", capability.id),
            )],
            redacted: true,
            replay_safe: plan.replay_safe,
            diagnostic_class: if denied {
                Some("approval_required".to_owned())
            } else {
                None
            },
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

    fn find_capability(&self, capability_id: &str) -> AppResult<CapabilityCard> {
        self.list_capabilities()?
            .into_iter()
            .find(|card| card.id == capability_id)
            .ok_or_else(|| AppError::State(format!("unknown capability: {capability_id}")))
    }
}
