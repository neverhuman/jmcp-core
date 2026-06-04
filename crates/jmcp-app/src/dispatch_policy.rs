use chrono::Utc;
use jmcp_domain::{
    EscalationPacket, Evidence, RiskTier, ToolCallMode, ToolCallPlan, ToolCallStatus,
    ToolObservation, WorkOrder,
};
use serde_json::json;
use uuid::Uuid;

use crate::{AppResult, AppState};

use crate::toolplane_effects::bounded_zyal_policy_effect;

impl AppState {
    pub(super) fn record_bounded_zyal_policy_allow(
        &self,
        work_order: &WorkOrder,
        risk_tier: RiskTier,
    ) -> AppResult<()> {
        let capability_id = zyal_capability_id(work_order);
        let idempotency_key = format!("zyal-policy-allow:{}", work_order.id);
        let work_order_uri = format!("jmcp://work-orders/{}", work_order.id);
        let policy_uri = "jmcp://policy/zyal/full-auto-bounded".to_owned();
        let store = self.store.lock().expect("store lock");
        let existing_plan = store.list_tool_call_plans()?.into_iter().find(|plan| {
            plan.capability_id == capability_id
                && plan.mode == ToolCallMode::Invoke
                && plan.idempotency_key.as_deref() == Some(idempotency_key.as_str())
        });
        let plan = match existing_plan {
            Some(plan) => plan,
            None => {
                let plan = ToolCallPlan {
                    id: Uuid::new_v4(),
                    capability_id: capability_id.clone(),
                    mode: ToolCallMode::Invoke,
                    input: work_order.task.payload.clone(),
                    risk_tier,
                    requires_approval: risk_tier.requires_approval_gate(),
                    lease_required: risk_tier.requires_lease(),
                    replay_safe: false,
                    idempotency_key: Some(idempotency_key),
                    plan_id: None,
                    plan_node_id: None,
                    status: ToolCallStatus::Completed,
                    created_at: Utc::now(),
                };
                store.record_tool_call_plan(&plan)?;
                plan
            }
        };
        let observation_exists = store
            .list_tool_observations()?
            .into_iter()
            .any(|observation| {
                observation.call_id == plan.id
                    && observation.capability_id == capability_id
                    && observation.status == ToolCallStatus::Completed
            });
        if !observation_exists {
            store.record_tool_observation(&ToolObservation {
                id: Uuid::new_v4(),
                call_id: plan.id,
                capability_id: capability_id.clone(),
                mode: ToolCallMode::Invoke,
                status: ToolCallStatus::Completed,
                output: json!({
                    "accepted": true,
                    "policyDecision": "allow",
                    "policy": "bounded_full_auto_zyal",
                    "riskTier": risk_tier,
                    "workOrderId": work_order.id,
                    "executionBoundary": work_order.task.payload.get("execution_boundary"),
                    "approvalRequiredByTier": risk_tier.requires_explicit_human_approval(),
                    "approvalSatisfiedBy": "jmcp.full_auto.bounded_policy"
                }),
                evidence: vec![
                    evidence("policy.allow", policy_uri.clone()),
                    evidence("work_order", work_order_uri.clone()),
                ],
                redacted: true,
                replay_safe: false,
                diagnostic_class: None,
                plan_id: None,
                plan_node_id: None,
                observed_at: Utc::now(),
            })?;
        }
        store.record_effect(&bounded_zyal_policy_effect(
            work_order,
            &capability_id,
            &policy_uri,
        ))?;
        let escalation_exists = store.list_escalation_packets()?.into_iter().any(|packet| {
            packet
                .evidence
                .iter()
                .any(|item| item.kind == "policy.allow" && item.uri == policy_uri)
                && packet
                    .evidence
                    .iter()
                    .any(|item| item.kind == "work_order" && item.uri == work_order_uri)
        });
        if !escalation_exists {
            store.record_escalation_packet(&EscalationPacket {
                id: Uuid::new_v4(),
                title: "Bounded full-auto ZYAL dispatch allowed".to_owned(),
                reason: format!(
                    "{capability_id} is R4, but this work order is bounded to jmcp.full_auto, live=false, workcell execution, pr_export_only persistence, and no direct persistence"
                ),
                risk_tier,
                requested_approval: false,
                rollback_plan: Some(
                    "Stop the dispatcher or cancel the work order; no direct workspace persistence is permitted by the execution boundary."
                        .to_owned(),
                ),
                evidence: vec![
                    evidence("policy.allow", policy_uri),
                    evidence("work_order", work_order_uri),
                ],
                created_at: Utc::now(),
            })?;
        }
        Ok(())
    }
}

fn zyal_capability_id(work_order: &WorkOrder) -> String {
    match work_order
        .task
        .payload
        .pointer("/metadata/autonomous_action_id")
        .and_then(serde_json::Value::as_str)
    {
        Some(action_id) => format!("zyal.manifest.{action_id}.run"),
        None => "zyal.run".to_owned(),
    }
}

fn evidence(kind: &str, uri: String) -> Evidence {
    Evidence {
        kind: kind.to_owned(),
        uri,
        captured_at: Utc::now(),
    }
}
