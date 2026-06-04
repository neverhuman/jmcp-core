use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Duration;
use jcp_core::{Envelope, LocalSigner, Subject};
use jmcp_domain::{
    AutonomousActionOverrides, Evidence, Lease, MicrotaskOverrides, WorkOrder, WorkOrderStatus,
};
use jmcp_store::SqliteStore;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{AppState, DispatchReport, MicrotaskExecutor};

enum Outcome {
    Evidence,
    Empty,
    Error,
}

/// A test [`MicrotaskExecutor`] that mirrors the production contract: it refuses
/// to act unless handed a lease valid for the work order + holder, then returns
/// a canned outcome.
struct StubExecutor {
    holder: Option<&'static str>,
    outcome: Outcome,
    saw_valid_lease: Arc<AtomicBool>,
    policy_audit_state: Option<AppState>,
}

impl StubExecutor {
    fn new(holder: Option<&'static str>, outcome: Outcome) -> Self {
        Self {
            holder,
            outcome,
            saw_valid_lease: Arc::new(AtomicBool::new(false)),
            policy_audit_state: None,
        }
    }

    fn expect_policy_audit_before_execute(mut self, state: AppState) -> Self {
        self.policy_audit_state = Some(state);
        self
    }
}

#[async_trait]
impl MicrotaskExecutor for StubExecutor {
    fn holder_for(&self, _kind: &str) -> Option<&'static str> {
        self.holder
    }

    async fn execute(
        &self,
        work_order: &WorkOrder,
        lease: &Lease,
        holder: &str,
    ) -> anyhow::Result<Vec<Evidence>> {
        lease
            .validate_for(work_order.id, holder)
            .map_err(|err| anyhow::anyhow!("invalid lease: {err:?}"))?;
        if let Some(state) = &self.policy_audit_state {
            assert_bounded_zyal_policy_allow(state, work_order.id);
        }
        self.saw_valid_lease.store(true, Ordering::SeqCst);
        match self.outcome {
            Outcome::Evidence => Ok(vec![Evidence {
                kind: "stub.digest".to_owned(),
                uri: "sha256:deadbeef".to_owned(),
                captured_at: chrono::Utc::now(),
            }]),
            Outcome::Empty => Ok(Vec::new()),
            Outcome::Error => anyhow::bail!("stub adapter failure"),
        }
    }
}

fn microtask_state(id: &str) -> (AppState, WorkOrder) {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let overrides = MicrotaskOverrides {
        repo: Some(".".to_owned()),
        ..MicrotaskOverrides::default()
    };
    let work_order = state.submit_microtask(id, overrides).unwrap();
    (state, work_order)
}

fn toolplane_records(state: &AppState, key: &str) -> Vec<Value> {
    state.tool_calls().unwrap()[key].as_array().unwrap().clone()
}

fn assert_bounded_zyal_policy_allow(state: &AppState, work_order_id: Uuid) {
    let work_order_id = work_order_id.to_string();
    let plans = toolplane_records(state, "plans");
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0]["mode"], "invoke");
    assert_eq!(plans[0]["status"], "completed");
    assert_eq!(plans[0]["riskTier"], "r4");
    assert_eq!(plans[0]["requiresApproval"], true);
    assert_eq!(plans[0]["leaseRequired"], true);
    assert_eq!(
        plans[0]["idempotencyKey"],
        format!("zyal-policy-allow:{work_order_id}")
    );

    let observations = toolplane_records(state, "observations");
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0]["status"], "completed");
    assert_eq!(observations[0]["output"]["policyDecision"], "allow");
    assert_eq!(
        observations[0]["output"]["approvalSatisfiedBy"],
        "jmcp.full_auto.bounded_policy"
    );
    assert_eq!(observations[0]["output"]["workOrderId"], work_order_id);
    assert!(observations[0]["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["kind"] == "policy.allow"));

    let escalations = toolplane_records(state, "escalations");
    assert_eq!(escalations.len(), 1);
    assert_eq!(escalations[0]["riskTier"], "r4");
    assert_eq!(escalations[0]["requestedApproval"], false);
    assert!(escalations[0]["reason"]
        .as_str()
        .unwrap()
        .contains("jmcp.full_auto"));

    let effects = state.list_effects().unwrap();
    let effects = effects.as_array().expect("effects array");
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0]["work_order_id"], work_order_id);
    assert_eq!(effects[0]["effect_kind"], "zyal.policy.allow");
}

#[tokio::test]
async fn dispatch_completes_microtask_and_attaches_evidence() {
    let (state, work_order) = microtask_state("jankurai.repo-refresh-audit");
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Evidence);
    let saw_lease = executor.saw_valid_lease.clone();

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(
        report,
        DispatchReport {
            completed: 1,
            failed: 0,
            skipped: 0
        }
    );
    assert!(
        saw_lease.load(Ordering::SeqCst),
        "executor must run only under a valid lease"
    );
    let stored = state.work_order(work_order.id).unwrap().unwrap();
    assert_eq!(stored.status, WorkOrderStatus::Completed);
    assert_eq!(stored.evidence.len(), 1);
    assert_eq!(stored.evidence[0].kind, "stub.digest");
}

#[tokio::test]
async fn dispatch_reclaims_expired_leased_microtask_after_crash() {
    let (state, work_order) = microtask_state("jankurai.repo-refresh-audit");
    state
        .claim_work_order(work_order.id, "jankurai", Duration::seconds(-1))
        .unwrap();
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Leased
    );
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report.completed, 1);
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Completed
    );
}

#[tokio::test]
async fn dispatch_does_not_reclaim_unexpired_leased_microtask() {
    let (state, work_order) = microtask_state("jankurai.repo-refresh-audit");
    state
        .claim_work_order(work_order.id, "jankurai", Duration::minutes(5))
        .unwrap();
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report, DispatchReport::default());
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Leased
    );
}

#[tokio::test]
async fn dispatch_fails_closed_on_empty_evidence() {
    let (state, work_order) = microtask_state("jankurai.repo-refresh-audit");
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Empty);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report.failed, 1);
    let stored = state.work_order(work_order.id).unwrap().unwrap();
    assert_eq!(stored.status, WorkOrderStatus::Failed);
    assert!(stored
        .attention
        .iter()
        .any(|attention| attention.reason.contains("no_evidence_produced")));
}

#[tokio::test]
async fn dispatch_fails_closed_on_executor_error() {
    let (state, work_order) = microtask_state("jankurai.repo-refresh-audit");
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Error);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report.failed, 1);
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Failed
    );
}

#[tokio::test]
async fn dispatch_skips_unroutable_kind_and_leaves_it_submitted() {
    let (state, work_order) = microtask_state("research.concept-scan");
    let executor = StubExecutor::new(None, Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report.skipped, 1);
    assert_eq!(report.completed, 0);
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Submitted,
        "an unroutable kind is left for a later run, not failed"
    );
}

#[tokio::test]
async fn dispatch_ignores_non_microtask_submitted_work_order() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let signer = LocalSigner::load_or_create_default().unwrap();
    // R0-looking, but NOT minted by the microtask planner.
    let envelope = signer.sign(Envelope::new(
        Subject::from_str("tenant/service/entity").unwrap(),
        "reason",
        json!({ "evidence_oriented": true, "live": false }),
    ));
    let work_order = state.submit_envelope(envelope).unwrap();
    let executor = StubExecutor::new(Some("jekko"), Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report, DispatchReport::default());
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Submitted
    );
}

#[tokio::test]
async fn dispatch_completes_bounded_full_auto_zyal_work_order() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let work_order = state
        .submit_autonomous_action(
            "cache-reduction-validity-check",
            AutonomousActionOverrides::default(),
        )
        .unwrap();
    let executor = StubExecutor::new(Some("zyal"), Outcome::Evidence)
        .expect_policy_audit_before_execute(state.clone());

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(
        report,
        DispatchReport {
            completed: 1,
            failed: 0,
            skipped: 0
        }
    );
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Completed
    );
    assert_bounded_zyal_policy_allow(&state, work_order.id);

    let replay_report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();
    assert_eq!(replay_report, DispatchReport::default());
    assert_bounded_zyal_policy_allow(&state, work_order.id);
}

#[tokio::test]
async fn dispatch_skips_unroutable_bounded_zyal_before_writing_policy_audit() {
    // R4 audit-before-claim ordering: the holder check runs before
    // record_bounded_zyal_policy_allow, so an unroutable bounded full-auto zyal
    // work order is skipped without minting any plan/observation/escalation.
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let work_order = state
        .submit_autonomous_action(
            "cache-reduction-validity-check",
            AutonomousActionOverrides::default(),
        )
        .unwrap();
    let executor = StubExecutor::new(None, Outcome::Evidence);
    let saw_lease = executor.saw_valid_lease.clone();

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(
        report,
        DispatchReport {
            completed: 0,
            failed: 0,
            skipped: 1
        }
    );
    assert!(
        !saw_lease.load(Ordering::SeqCst),
        "an unroutable kind is never leased or executed"
    );
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Submitted,
        "an unroutable bounded zyal order is left for a later run, not failed"
    );
    // The policy audit runs only after the holder check, so nothing was recorded.
    assert!(toolplane_records(&state, "plans").is_empty());
    assert!(toolplane_records(&state, "observations").is_empty());
    assert!(toolplane_records(&state, "escalations").is_empty());
}

#[tokio::test]
async fn dispatch_ignores_user_submitted_zyal_work_order() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let signer = LocalSigner::load_or_create_default().unwrap();
    let envelope = signer.sign(Envelope::new(
        Subject::from_str("tenant/zyal/manual").unwrap(),
        "zyal.run",
        json!({
            "manifest": {},
            "live": false,
            "execution_boundary": {
                "workcell": true,
                "allowed_slices": ["."],
                "persistence": "pr_export_only",
                "direct_persistence": false,
                "pty": "pty_disabled"
            }
        }),
    ));
    let work_order = state.submit_envelope(envelope).unwrap();
    let executor = StubExecutor::new(Some("zyal"), Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report, DispatchReport::default());
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Submitted
    );
    assert!(toolplane_records(&state, "plans").is_empty());
    assert!(toolplane_records(&state, "observations").is_empty());
    assert!(toolplane_records(&state, "escalations").is_empty());
}

#[tokio::test]
async fn dispatch_skips_live_microtask() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let signer = LocalSigner::load_or_create_default().unwrap();
    let envelope = signer.sign(Envelope::new(
        Subject::from_str("jmcp/jankurai/live").unwrap(),
        "jankurai.proof",
        json!({ "metadata": { "microtask": true }, "evidence_oriented": true, "live": true }),
    ));
    let work_order = state.submit_envelope(envelope).unwrap();
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report, DispatchReport::default());
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Submitted,
        "live microtasks require the approval path, never auto-dispatch"
    );
}

#[tokio::test]
async fn dispatch_skips_microtask_without_workcell_boundary() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let signer = LocalSigner::load_or_create_default().unwrap();
    let envelope = signer.sign(Envelope::new(
        Subject::from_str("jmcp/jankurai/legacy").unwrap(),
        "jankurai.proof",
        json!({ "metadata": { "microtask": true }, "evidence_oriented": true, "live": false }),
    ));
    let work_order = state.submit_envelope(envelope).unwrap();
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report, DispatchReport::default());
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Submitted
    );
}

#[tokio::test]
async fn dispatch_skips_microtask_with_direct_persistence_boundary() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let signer = LocalSigner::load_or_create_default().unwrap();
    let envelope = signer.sign(Envelope::new(
        Subject::from_str("jmcp/jankurai/direct").unwrap(),
        "jankurai.proof",
        json!({
            "metadata": { "microtask": true },
            "evidence_oriented": true,
            "live": false,
            "execution_boundary": {
                "workcell": true,
                "allowed_slices": ["."],
                "persistence": "direct_workspace_write",
                "direct_persistence": true,
                "pty": "pty_disabled"
            }
        }),
    ));
    let work_order = state.submit_envelope(envelope).unwrap();
    let executor = StubExecutor::new(Some("jankurai"), Outcome::Evidence);

    let report = state
        .dispatch_microtasks_once(&executor, Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(report, DispatchReport::default());
    assert_eq!(
        state.work_order(work_order.id).unwrap().unwrap().status,
        WorkOrderStatus::Submitted
    );
}

#[test]
fn generate_microtask_if_absent_dedups_open_microtask_per_repo() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let here = MicrotaskOverrides {
        repo: Some(".".to_owned()),
        ..MicrotaskOverrides::default()
    };

    let first = state
        .generate_microtask_if_absent("jankurai.repo-refresh-audit", here.clone())
        .unwrap();
    assert!(first.is_some(), "first generation enqueues");

    let second = state
        .generate_microtask_if_absent("jankurai.repo-refresh-audit", here)
        .unwrap();
    assert!(
        second.is_none(),
        "an already-open microtask for the same repo is not re-enqueued"
    );

    let other_repo = MicrotaskOverrides {
        repo: Some("other".to_owned()),
        ..MicrotaskOverrides::default()
    };
    let third = state
        .generate_microtask_if_absent("jankurai.repo-refresh-audit", other_repo)
        .unwrap();
    assert!(third.is_some(), "a different repo is not a duplicate");
}
