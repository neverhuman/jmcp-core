use chrono::Utc;
use jmcp_domain::{
    PlanDAG, PlanStatus, PlanStepStatus, ToolCallMode, ToolCallRequest, ToolCallStatus,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};

use super::calls::PlanAssociation;
use super::support::{escalation_for, evidence};

impl AppState {
    pub fn execute_plan(&self, id: Uuid) -> AppResult<PlanDAG> {
        let mut plan = self
            .store
            .lock()
            .expect("store lock")
            .get_plan_dag(id)?
            .ok_or_else(|| AppError::State(format!("plan not found: {id}")))?;

        if matches!(
            plan.status,
            PlanStatus::Completed | PlanStatus::Cancelled | PlanStatus::Failed | PlanStatus::Denied
        ) {
            return Ok(plan);
        }

        plan.status = PlanStatus::Executing;
        plan.updated_at = Utc::now();
        self.record_plan_transition(&plan)?;

        for index in 0..plan.nodes.len() {
            if self.plan_is_cancelled(id)? {
                return self.cancel_plan(id);
            }

            let node_id = plan.nodes[index].id.clone();
            let capability_id = plan.nodes[index].capability_id.clone();
            let node_risk = plan.nodes[index].risk_tier;

            if node_risk.requires_lease() || node_risk.requires_approval_gate() {
                plan.status = PlanStatus::Denied;
                plan.nodes[index].status = PlanStepStatus::Blocked;
                plan.updated_at = Utc::now();
                let packet = escalation_for(
                    node_risk,
                    "Plan node requires a lease or approval gate",
                    format!(
                        "Plan {} node {} cannot execute automatically before approval",
                        plan.id, node_id
                    ),
                );
                let store = self.store.lock().expect("store lock");
                store.record_plan_dag(&plan)?;
                store.record_escalation_packet(&packet)?;
                return Ok(plan);
            }

            plan.nodes[index].status = PlanStepStatus::Running;
            plan.updated_at = Utc::now();
            self.record_plan_transition(&plan)?;

            let status = match capability_id {
                Some(capability_id) => {
                    let observation = self.broker_tool_call_with_plan(
                        &capability_id,
                        ToolCallRequest {
                            input: plan_node_input(&plan, index, &node_id),
                            reason: Some(format!(
                                "plan {} node {} execution",
                                plan.id, plan.nodes[index].id
                            )),
                            lease_holder: None,
                            idempotency_key: Some(format!("{}:{}", plan.id, plan.nodes[index].id)),
                            approval_work_order_id: None,
                        },
                        ToolCallMode::Invoke,
                        Some(PlanAssociation {
                            plan_id: plan.id,
                            node_id: plan.nodes[index].id.clone(),
                        }),
                    )?;
                    observation.status
                }
                None => ToolCallStatus::Completed,
            };

            plan.nodes[index].status = plan_step_status(status);
            plan.updated_at = Utc::now();
            self.record_plan_transition(&plan)?;

            match status {
                ToolCallStatus::Completed | ToolCallStatus::DryRunReady => {}
                ToolCallStatus::Denied => {
                    plan.status = PlanStatus::Denied;
                    plan.updated_at = Utc::now();
                    self.record_plan_transition(&plan)?;
                    return Ok(plan);
                }
                ToolCallStatus::Cancelled => {
                    plan.status = PlanStatus::Cancelled;
                    plan.updated_at = Utc::now();
                    self.record_plan_transition(&plan)?;
                    return Ok(plan);
                }
                ToolCallStatus::Planned | ToolCallStatus::Failed | ToolCallStatus::Quarantined => {
                    plan.status = PlanStatus::Failed;
                    plan.updated_at = Utc::now();
                    self.record_plan_transition(&plan)?;
                    return Ok(plan);
                }
            }
        }

        plan.status = PlanStatus::Completed;
        plan.updated_at = Utc::now();
        plan.evidence.push(evidence(
            "plan.executed",
            &format!("jmcp://plan/{id}/executed"),
        ));
        self.record_plan_transition(&plan)?;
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
            if !matches!(
                node.status,
                PlanStepStatus::Completed | PlanStepStatus::Failed
            ) {
                node.status = PlanStepStatus::Cancelled;
            }
        }
        self.record_plan_transition(&plan)?;
        Ok(plan)
    }

    fn record_plan_transition(&self, plan: &PlanDAG) -> AppResult<()> {
        self.store
            .lock()
            .expect("store lock")
            .record_plan_dag(plan)?;
        Ok(())
    }

    fn plan_is_cancelled(&self, id: Uuid) -> AppResult<bool> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .get_plan_dag(id)?
            .map(|plan| plan.status == PlanStatus::Cancelled)
            .unwrap_or(false))
    }
}

fn plan_node_input(plan: &PlanDAG, index: usize, node_id: &str) -> Value {
    json!({
        "planId": plan.id,
        "nodeId": node_id,
        "objective": &plan.objective,
        "title": &plan.nodes[index].title,
    })
}

fn plan_step_status(status: ToolCallStatus) -> PlanStepStatus {
    match status {
        ToolCallStatus::Completed | ToolCallStatus::DryRunReady => PlanStepStatus::Completed,
        ToolCallStatus::Denied => PlanStepStatus::Blocked,
        ToolCallStatus::Cancelled => PlanStepStatus::Cancelled,
        ToolCallStatus::Failed | ToolCallStatus::Quarantined | ToolCallStatus::Planned => {
            PlanStepStatus::Failed
        }
    }
}
