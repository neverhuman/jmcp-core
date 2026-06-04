use chrono::Utc;
use jmcp_domain::{
    ApprovalDecision, CapabilityCard, RiskTier, ToolCallRequest, WorkOrder, WorkOrderStatus,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{AppError, AppResult, AppState};

impl AppState {
    pub fn create_tool_call_approval_request(
        &self,
        capability_id: &str,
        request: ToolCallRequest,
    ) -> AppResult<WorkOrder> {
        let capability = self
            .list_capabilities()?
            .into_iter()
            .find(|card| card.id == capability_id)
            .ok_or_else(|| AppError::State(format!("unknown capability: {capability_id}")))?;
        if capability.risk_tier == RiskTier::R5 {
            return Err(AppError::State(
                "R5 capabilities are manual-only and cannot be pre-approved".to_owned(),
            ));
        }
        if !capability.risk_tier.requires_approval_gate() {
            return Err(AppError::State(format!(
                "{} does not require approval",
                capability.id
            )));
        }

        let work_order = WorkOrder::submit(
            format!("tool/approval/{}", capability.id),
            "tool.invoke.approval",
            tool_approval_payload(&capability, &request),
        );
        self.store
            .lock()
            .expect("store lock")
            .append_work_order("tool.invoke.approval_requested", &work_order)?;
        Ok(work_order)
    }

    pub(super) fn consume_tool_call_approval(
        &self,
        capability: &CapabilityCard,
        request: &ToolCallRequest,
    ) -> AppResult<Option<ApprovalDenial>> {
        if capability.risk_tier == RiskTier::R5 {
            return Ok(Some(ApprovalDenial::new(
                "manual_only",
                "R5 capabilities are manual-only",
            )));
        }
        if !capability.risk_tier.requires_approval_gate() {
            return Ok(None);
        }

        let Some(work_order_id) = request.approval_work_order_id else {
            return Ok(Some(ApprovalDenial::new(
                "approval_required",
                "missing approvalWorkOrderId",
            )));
        };

        let store = self.store.lock().expect("store lock");
        let mut work_order = store.get_work_order(work_order_id)?.ok_or_else(|| {
            AppError::State(format!("approval work order not found: {work_order_id}"))
        })?;

        if work_order.status != WorkOrderStatus::Approved {
            return Ok(Some(ApprovalDenial::new(
                "approval_not_approved",
                "approval work order is not approved",
            )));
        }
        if work_order.task.kind != "tool.invoke.approval" {
            return Ok(Some(ApprovalDenial::new(
                "approval_wrong_kind",
                "approval work order is not a tool invocation approval",
            )));
        }
        if !approval_payload_matches(capability, request, &work_order.task.payload) {
            return Ok(Some(ApprovalDenial::new(
                "approval_binding_mismatch",
                "approval work order is not bound to this capability and input",
            )));
        }

        let now = Utc::now();
        let approved = store.list_approvals()?.into_iter().any(|approval| {
            approval.work_order_id == work_order_id
                && approval.decision == Some(ApprovalDecision::Approved)
                && approval.expires_at >= now
        });
        if !approved {
            return Ok(Some(ApprovalDenial::new(
                "approval_expired",
                "approval decision is missing or expired",
            )));
        }

        work_order.complete()?;
        store.append_work_order("tool.invoke.approval_consumed", &work_order)?;
        Ok(None)
    }
}

pub(super) struct ApprovalDenial {
    pub(super) diagnostic_class: String,
    pub(super) reason: String,
}

impl ApprovalDenial {
    fn new(diagnostic_class: &str, reason: &str) -> Self {
        Self {
            diagnostic_class: diagnostic_class.to_owned(),
            reason: reason.to_owned(),
        }
    }
}

pub(super) fn input_hash(value: &Value) -> String {
    let mut canonical = String::new();
    write_canonical_json(value, &mut canonical);
    format!(
        "sha256:{}",
        hex::encode(Sha256::digest(canonical.as_bytes()))
    )
}

fn tool_approval_payload(capability: &CapabilityCard, request: &ToolCallRequest) -> Value {
    json!({
        "capabilityId": capability.id,
        "inputHash": input_hash(&request.input),
        "idempotencyKey": request.idempotency_key,
        "riskTier": capability.risk_tier,
        "sideEffectClass": capability.side_effects,
    })
}

fn approval_payload_matches(
    capability: &CapabilityCard,
    request: &ToolCallRequest,
    payload: &Value,
) -> bool {
    payload.get("capabilityId").and_then(Value::as_str) == Some(capability.id.as_str())
        && payload.get("inputHash").and_then(Value::as_str)
            == Some(input_hash(&request.input).as_str())
        && payload.get("riskTier") == Some(&json!(capability.risk_tier))
        && payload.get("sideEffectClass") == Some(&json!(capability.side_effects))
        && payload.get("idempotencyKey") == Some(&json!(request.idempotency_key))
}

fn write_canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Value::Number(value) => out.push_str(&value.to_string()),
        Value::String(value) => out.push_str(&serde_json::to_string(value).unwrap()),
        Value::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical_json(value, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            let mut entries = map.iter().collect::<Vec<_>>();
            entries.sort_by(|(left, _), (right, _)| left.cmp(right));
            for (index, (key, value)) in entries.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push(':');
                write_canonical_json(value, out);
            }
            out.push('}');
        }
    }
}
