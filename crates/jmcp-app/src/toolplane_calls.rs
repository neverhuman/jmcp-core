use chrono::Utc;
use jmcp_domain::{
    CapabilityCard, SideEffectClass, ToolCallMode, ToolCallPlan, ToolCallRequest, ToolObservation,
};
use serde_json::json;
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};

use super::broker;
use super::support::{escalation_for, evidence};

#[derive(Clone, Debug)]
pub(super) struct PlanAssociation {
    pub(super) plan_id: Uuid,
    pub(super) node_id: String,
}

impl AppState {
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

    fn broker_tool_call(
        &self,
        capability_id: &str,
        request: ToolCallRequest,
        mode: ToolCallMode,
    ) -> AppResult<ToolObservation> {
        self.broker_tool_call_with_plan(capability_id, request, mode, None)
    }

    pub(super) fn broker_tool_call_with_plan(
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
        let plan = tool_call_plan(
            &capability,
            &request,
            mode,
            association.as_ref(),
            &execution,
        );
        let observation = tool_observation(&capability, &plan, request, execution);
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

    pub(super) fn find_capability(&self, capability_id: &str) -> AppResult<CapabilityCard> {
        self.list_capabilities()?
            .into_iter()
            .find(|card| card.id == capability_id)
            .ok_or_else(|| AppError::State(format!("unknown capability: {capability_id}")))
    }
}

fn tool_call_plan(
    capability: &CapabilityCard,
    request: &ToolCallRequest,
    mode: ToolCallMode,
    association: Option<&PlanAssociation>,
    execution: &broker::BrokerExecution,
) -> ToolCallPlan {
    ToolCallPlan {
        id: Uuid::new_v4(),
        capability_id: capability.id.clone(),
        mode,
        input: request.input.clone(),
        risk_tier: capability.risk_tier,
        requires_approval: capability.risk_tier.requires_approval_gate(),
        lease_required: capability.risk_tier.requires_lease(),
        replay_safe: mode == ToolCallMode::DryRun
            || capability.side_effects == SideEffectClass::ReadOnly,
        idempotency_key: request.idempotency_key.clone(),
        plan_id: association.map(|association| association.plan_id),
        plan_node_id: association.map(|association| association.node_id.clone()),
        status: execution.status,
        created_at: Utc::now(),
    }
}

fn tool_observation(
    capability: &CapabilityCard,
    plan: &ToolCallPlan,
    request: ToolCallRequest,
    execution: broker::BrokerExecution,
) -> ToolObservation {
    let mut output = execution.output;
    if let Some(reason) = request.reason {
        output["requestReason"] = json!(reason);
    }
    let mut observation_evidence = vec![evidence(
        "capability.card",
        &format!("jmcp://capability/{}", capability.id),
    )];
    observation_evidence.extend(execution.evidence);
    ToolObservation {
        id: Uuid::new_v4(),
        call_id: plan.id,
        capability_id: capability.id.clone(),
        mode: plan.mode,
        status: execution.status,
        output,
        evidence: observation_evidence,
        redacted: execution.redacted,
        replay_safe: plan.replay_safe,
        diagnostic_class: execution.diagnostic_class,
        plan_id: plan.plan_id,
        plan_node_id: plan.plan_node_id.clone(),
        observed_at: Utc::now(),
    }
}
