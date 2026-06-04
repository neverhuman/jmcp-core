use jmcp_domain::{RiskTier, WorkOrder, WorkOrderStatus};
use serde_json::Value;

/// True when the work order was minted by the microtask planner
/// (`payload.metadata.microtask == true`), vs a user submission or a coarser action.
pub(super) fn is_microtask(work_order: &WorkOrder) -> bool {
    match work_order
        .task
        .payload
        .pointer("/metadata/microtask")
        .and_then(Value::as_bool)
    {
        Some(microtask) => microtask,
        None => false,
    }
}

/// The auto-dispatch gate: a `Submitted` microtask that is evidence-only and
/// non-live, or a bounded full-auto `zyal.run` scaffold. Everything else is
/// left for the approval path and never auto-run.
pub(super) fn is_auto_dispatchable(work_order: &WorkOrder) -> bool {
    if work_order.status != WorkOrderStatus::Submitted {
        return false;
    }
    let payload = &work_order.task.payload;
    let evidence_oriented = match payload.get("evidence_oriented").and_then(Value::as_bool) {
        Some(evidence_oriented) => evidence_oriented,
        None => false,
    };
    let live = match payload.get("live").and_then(Value::as_bool) {
        Some(live) => live,
        None => false,
    };
    (is_microtask(work_order) && evidence_oriented && !live && has_workcell_boundary(payload))
        || bounded_zyal_risk_tier(work_order).is_some()
}

pub(super) fn bounded_zyal_risk_tier(work_order: &WorkOrder) -> Option<RiskTier> {
    if work_order.task.kind != "zyal.run" {
        return None;
    }
    let risk_tier = RiskTier::R4;
    if !risk_tier.requires_explicit_human_approval() {
        return None;
    }
    let payload = &work_order.task.payload;
    let full_auto = payload
        .pointer("/metadata/submitted_by")
        .and_then(Value::as_str)
        == Some("jmcp.full_auto");
    let live = match payload.get("live").and_then(Value::as_bool) {
        Some(live) => live,
        None => false,
    };
    (full_auto && !live && has_workcell_boundary(payload)).then_some(risk_tier)
}

fn has_workcell_boundary(payload: &Value) -> bool {
    let Some(boundary) = payload.get("execution_boundary") else {
        return false;
    };
    let workcell = match boundary.get("workcell").and_then(Value::as_bool) {
        Some(workcell) => workcell,
        None => false,
    };
    let persistence = match boundary.get("persistence").and_then(Value::as_str) {
        Some(persistence) => persistence,
        None => "",
    };
    let direct_persistence = match boundary.get("direct_persistence").and_then(Value::as_bool) {
        Some(direct_persistence) => direct_persistence,
        None => true,
    };
    let has_slice = match boundary.get("allowed_slices").and_then(Value::as_array) {
        Some(slices) => !slices.is_empty(),
        None => false,
    };
    workcell && persistence == "pr_export_only" && !direct_persistence && has_slice
}
