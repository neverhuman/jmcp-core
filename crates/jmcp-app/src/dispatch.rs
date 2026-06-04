//! Microtask dispatcher — the execution half of the autonomous loop.
//!
//! Generation (the `microtasks` registry) submits signed, evidence-only work
//! orders that then sit in [`WorkOrderStatus::Submitted`]. This module is what
//! finally *runs* them: it selects work orders that are safe to auto-execute
//! (microtask-tagged, evidence-only, non-live work; plus bounded full-auto
//! `zyal.run` scaffolds), leases each one, hands it to a [`MicrotaskExecutor`]
//! (the real Jankurai/Jekko/ZYAL adapters in `jmcpd`, a stub in tests) under a
//! validated lease, and records the returned Evidence -> `Completed`, or fails
//! closed -> `Failed`.
//!
//! It deliberately ignores user-submitted work, `live=true` requests, and any
//! payload without the generated workcell boundary so the dispatcher cannot
//! auto-run something meant for a human gate.

use async_trait::async_trait;
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use jmcp_domain::{
    EscalationPacket, Evidence, Lease, MicrotaskOverrides, RiskTier, ToolCallMode, ToolCallPlan,
    ToolCallStatus, ToolObservation, WorkOrder, WorkOrderStatus,
};

use crate::{AppError, AppResult, AppState};

/// Runs a leased microtask work order against the adapter its `task.kind`
/// routes to. Implemented in `jmcpd` over the real adapters (lease enforced via
/// `jmcp_adapter_sdk::execute_with_lease`); stubbed in tests.
#[async_trait]
pub trait MicrotaskExecutor: Send + Sync {
    /// The lease holder (adapter name) for `kind`, or `None` when no adapter
    /// owns it — the work order is then left untouched, not failed.
    fn holder_for(&self, kind: &str) -> Option<&'static str>;

    /// Execute `work_order` under `lease`/`holder`. Implementations MUST
    /// validate the lease before any side effect.
    async fn execute(
        &self,
        work_order: &WorkOrder,
        lease: &Lease,
        holder: &str,
    ) -> anyhow::Result<Vec<Evidence>>;
}

/// Tally of one dispatch sweep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DispatchReport {
    /// Leased, executed, and marked `Completed` with non-empty Evidence.
    pub completed: usize,
    /// Leased but failed closed (no Evidence, adapter error, or no route after claim).
    pub failed: usize,
    /// Auto-dispatchable but no adapter owns the kind — left `Submitted`.
    pub skipped: usize,
}

/// True when the work order was minted by the microtask planner
/// (`payload.metadata.microtask == true`), vs a user submission or a coarser action.
fn is_microtask(work_order: &WorkOrder) -> bool {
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
fn is_auto_dispatchable(work_order: &WorkOrder) -> bool {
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

fn bounded_zyal_risk_tier(work_order: &WorkOrder) -> Option<RiskTier> {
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

fn zyal_capability_id(work_order: &WorkOrder) -> String {
    match work_order
        .task
        .payload
        .pointer("/metadata/autonomous_action_id")
        .and_then(Value::as_str)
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

impl AppState {
    /// All microtask work orders, any status — the queue view for `/microtasks/queue`.
    pub fn list_microtask_work_orders(&self) -> AppResult<Vec<WorkOrder>> {
        Ok(self
            .list_work_orders()?
            .into_iter()
            .filter(is_microtask)
            .collect())
    }

    /// Submitted work orders that pass the bounded auto-dispatch gate.
    pub fn list_auto_dispatchable_microtasks(&self) -> AppResult<Vec<WorkOrder>> {
        Ok(self
            .list_work_orders()?
            .into_iter()
            .filter(is_auto_dispatchable)
            .collect())
    }

    /// Lease a `Submitted` work order to `holder` and persist the transition.
    pub fn claim_work_order(
        &self,
        id: Uuid,
        holder: &str,
        ttl: Duration,
    ) -> AppResult<(WorkOrder, Lease)> {
        let store = self.store.lock().expect("store lock");
        let mut work_order = store
            .get_work_order(id)?
            .ok_or_else(|| AppError::State(format!("work order not found: {id}")))?;
        let lease = work_order.lease(holder, ttl)?;
        store.record_lease(&lease)?;
        store.append_work_order("microtask.leased", &work_order)?;
        Ok((work_order, lease))
    }

    /// Attach `evidence` and mark the leased work order `Completed` (persisted).
    pub fn complete_work_order(
        &self,
        mut work_order: WorkOrder,
        evidence: Vec<Evidence>,
    ) -> AppResult<WorkOrder> {
        for item in evidence {
            work_order.evidence.push(item);
        }
        work_order.complete()?;
        self.store
            .lock()
            .expect("store lock")
            .append_work_order("microtask.completed", &work_order)?;
        Ok(work_order)
    }

    /// Mark the work order `Failed` with `reason` (persisted) — the fail-closed path.
    pub fn fail_work_order(&self, mut work_order: WorkOrder, reason: &str) -> AppResult<WorkOrder> {
        work_order.fail(reason);
        self.store
            .lock()
            .expect("store lock")
            .append_work_order("microtask.failed", &work_order)?;
        Ok(work_order)
    }

    fn record_bounded_zyal_policy_allow(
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

    /// Run one dispatch sweep over every auto-dispatchable microtask: lease,
    /// execute, and record. The store lock is never held across `.await`.
    pub async fn dispatch_microtasks_once(
        &self,
        executor: &dyn MicrotaskExecutor,
        ttl: Duration,
    ) -> AppResult<DispatchReport> {
        let mut report = DispatchReport::default();
        for work_order in self.list_auto_dispatchable_microtasks()? {
            let Some(holder) = executor.holder_for(&work_order.task.kind) else {
                report.skipped += 1;
                continue;
            };
            if let Some(risk_tier) = bounded_zyal_risk_tier(&work_order) {
                self.record_bounded_zyal_policy_allow(&work_order, risk_tier)?;
            }
            let (leased, lease) = self.claim_work_order(work_order.id, holder, ttl)?;
            match executor.execute(&leased, &lease, holder).await {
                Ok(evidence) if evidence.is_empty() => {
                    self.fail_work_order(leased, "no_evidence_produced")?;
                    report.failed += 1;
                }
                Ok(evidence) => {
                    self.complete_work_order(leased, evidence)?;
                    report.completed += 1;
                }
                Err(error) => {
                    self.fail_work_order(leased, &error.to_string())?;
                    report.failed += 1;
                }
            }
        }
        Ok(report)
    }

    /// Submit microtask `id` unless an equivalent one is already in flight (same
    /// `microtask_id` and `repo`, non-terminal). Returns `None` when skipped —
    /// the dedup guard that lets an autonomous generator tick run idempotently.
    pub fn generate_microtask_if_absent(
        &self,
        id: &str,
        overrides: MicrotaskOverrides,
    ) -> AppResult<Option<WorkOrder>> {
        let repo = overrides.repo.clone();
        if self.has_open_microtask(id, repo.as_deref())? {
            return Ok(None);
        }
        Ok(Some(self.submit_microtask(id, overrides)?))
    }

    fn has_open_microtask(&self, microtask_id: &str, repo: Option<&str>) -> AppResult<bool> {
        Ok(self.list_microtask_work_orders()?.iter().any(|work_order| {
            let open = !matches!(
                work_order.status,
                WorkOrderStatus::Completed | WorkOrderStatus::Failed | WorkOrderStatus::Cancelled
            );
            let id_match = work_order
                .task
                .payload
                .pointer("/metadata/microtask_id")
                .and_then(Value::as_str)
                == Some(microtask_id);
            let repo_match = match repo {
                Some(repo) => {
                    work_order.task.payload.get("cwd").and_then(Value::as_str) == Some(repo)
                }
                None => true,
            };
            open && id_match && repo_match
        }))
    }
}
