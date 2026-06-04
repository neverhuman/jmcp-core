use chrono::Utc;
use jmcp_domain::{
    CapabilityCard, SideEffectClass, ToolCallMode, ToolCallPlan, ToolCallRequest, ToolObservation,
};
use serde_json::json;
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};

use super::broker;
use super::redaction::{redact_evidence, redact_value};
use super::support::{escalation_for, evidence};
use crate::toolplane_effects::tool_invoke_effect;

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
        let approval_denial = if mode == ToolCallMode::Invoke {
            self.consume_tool_call_approval(&capability, &request)?
        } else {
            None
        };
        let denied = mode == ToolCallMode::Invoke
            && (approval_denial.is_some()
                || (!capability.risk_tier.auto_allowed()
                    && !capability.risk_tier.requires_approval_gate()));
        let execution = match (mode, denied) {
            (ToolCallMode::DryRun, _) => broker::BrokerExecution::dry_run(&capability),
            (ToolCallMode::Invoke, true) => approval_denial.map_or_else(
                || broker::BrokerExecution::denied(&capability),
                |denial| {
                    broker::BrokerExecution::denied_for(
                        &capability,
                        denial.reason,
                        denial.diagnostic_class,
                    )
                },
            ),
            (ToolCallMode::Invoke, false) => {
                self.execute_tool_capability(&capability, request.input.clone())
            }
        };
        let approval_work_order_id = request.approval_work_order_id;
        let lease_holder = request.lease_holder.clone();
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
        if let Some(effect) = tool_invoke_effect(
            &capability,
            &plan,
            &observation,
            approval_work_order_id,
            lease_holder.as_deref(),
        ) {
            store.record_effect(&effect)?;
        }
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
    let (output, output_redacted) = redact_value(execution.output);
    let (output, reason_redacted) = attach_request_reason(output, request.reason);
    let mut observation_evidence = vec![evidence(
        "capability.card",
        &format!("jmcp://capability/{}", capability.id),
    )];
    let (execution_evidence, evidence_redacted) = redact_evidence(execution.evidence);
    observation_evidence.extend(execution_evidence);
    ToolObservation {
        id: Uuid::new_v4(),
        call_id: plan.id,
        capability_id: capability.id.clone(),
        mode: plan.mode,
        status: execution.status,
        output,
        evidence: observation_evidence,
        redacted: execution.redacted || output_redacted || reason_redacted || evidence_redacted,
        replay_safe: plan.replay_safe,
        diagnostic_class: execution.diagnostic_class,
        plan_id: plan.plan_id,
        plan_node_id: plan.plan_node_id.clone(),
        observed_at: Utc::now(),
    }
}

fn attach_request_reason(
    output: serde_json::Value,
    reason: Option<String>,
) -> (serde_json::Value, bool) {
    let Some(reason) = reason else {
        return (output, false);
    };
    let (reason, reason_redacted) = redact_value(json!(reason));
    match output {
        serde_json::Value::Object(mut map) => {
            map.insert("requestReason".to_owned(), reason);
            (serde_json::Value::Object(map), reason_redacted)
        }
        serde_json::Value::Null => (json!({ "requestReason": reason }), reason_redacted),
        other => (
            json!({
                "runtimeOutput": other,
                "requestReason": reason
            }),
            reason_redacted,
        ),
    }
}
