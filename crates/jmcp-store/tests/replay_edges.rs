//! Event-sourcing edge-case coverage for `jmcp-store`.
//!
//! These are integration tests over the public `SqliteStore` API. Every test
//! uses a fresh in-memory SQLite database (`SqliteStore::in_memory`) so they are
//! deterministic, offline, and isolated. They pin the replay invariants the
//! control plane depends on:
//!
//! - replaying the event log reconstructs the read-model projections byte-for-
//!   byte identically after the projection tables are wiped;
//! - replay never re-issues side effects (the `side_effects_reissued: false`
//!   invariant, plus the effect ledger keeps its recorded statuses);
//! - appending the same lifecycle aggregate id is last-write-wins in the
//!   projection while the event log keeps both events;
//! - `events_after` / `event_watermark` honor their `id` boundaries;
//! - an unknown `event_type` in the log is tolerated by replay.

use chrono::{DateTime, Duration, Utc};
use jmcp_domain::{
    Approval, ApprovalDecision, EffectLedgerEntry, EffectStatus, Evidence, Lease, WorkOrder,
    WorkOrderStatus,
};
use jmcp_store::SqliteStore;
use serde_json::json;
use uuid::Uuid;

fn anchor() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .expect("valid anchor time")
        .with_timezone(&Utc)
}

fn work_order(subject: &str) -> WorkOrder {
    let mut wo = WorkOrder::submit(subject, "demo", json!({ "subject": subject }));
    wo.created_at = anchor();
    wo.updated_at = anchor();
    wo
}

/// Snapshot of the projection tables that reconstruct identically across a
/// replay, captured as owned, comparable values so a pre/post-rebuild snapshot
/// can be asserted equal.
///
/// Work orders are captured by their core identity/status fields rather than the
/// whole struct: the live write path and the replay path populate the embedded
/// `work_order.evidence` vec differently (see
/// `replay_folds_evidence_into_work_orders_unlike_the_live_path`), so comparing
/// the full struct would conflate that documented asymmetry with an actual
/// projection drift.
fn projection_snapshot(store: &SqliteStore) -> Snapshot {
    Snapshot {
        work_orders: work_order_identities(store),
        leases: store.list_leases().unwrap(),
        approvals: store.list_approvals().unwrap(),
        evidence: store.list_evidence().unwrap(),
        effects: store.list_effects().unwrap(),
    }
}

fn work_order_identities(store: &SqliteStore) -> Vec<WorkOrderIdentity> {
    let mut work_orders = store.list_work_orders().unwrap();
    work_orders.sort_by(|left, right| left.id.cmp(&right.id));
    work_orders
        .into_iter()
        .map(|wo| WorkOrderIdentity {
            id: wo.id,
            subject: wo.subject,
            status: wo.status,
            task: wo.task,
            created_at: wo.created_at,
            updated_at: wo.updated_at,
        })
        .collect()
}

#[derive(Debug, PartialEq)]
struct WorkOrderIdentity {
    id: Uuid,
    subject: String,
    status: WorkOrderStatus,
    task: jmcp_domain::Task,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    work_orders: Vec<WorkOrderIdentity>,
    leases: Vec<Lease>,
    approvals: Vec<Approval>,
    evidence: Vec<Evidence>,
    effects: Vec<EffectLedgerEntry>,
}

// ---------------------------------------------------------------------------
// Replay reconstructs identical projections after a full wipe.
// ---------------------------------------------------------------------------

#[test]
fn replay_reconstructs_projections_identically_after_wipe() {
    let store = SqliteStore::in_memory().unwrap();

    let wo_a = work_order("t/s/a");
    let wo_b = work_order("t/s/b");
    store
        .append_work_order("work_order.submitted", &wo_a)
        .unwrap();
    store
        .append_work_order("work_order.submitted", &wo_b)
        .unwrap();

    let lease = Lease {
        work_order_id: wo_a.id,
        holder: "adapter".to_owned(),
        expires_at: anchor() + Duration::minutes(5),
    };
    let approval = Approval {
        work_order_id: wo_b.id,
        approver: "ops".to_owned(),
        expires_at: anchor() + Duration::minutes(5),
        decision: Some(ApprovalDecision::Approved),
    };
    let evidence = Evidence {
        kind: "command.digest".to_owned(),
        uri: "sha256:edge".to_owned(),
        captured_at: anchor(),
    };
    store.record_lease(&lease).unwrap();
    store.record_approval(&approval).unwrap();
    store.record_evidence(Some(wo_a.id), &evidence).unwrap();

    let before = projection_snapshot(&store);

    // Rebuild from the event log; the projection tables are dropped and rebuilt
    // entirely from events. The reconstructed read model must match exactly.
    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 2);

    let after = projection_snapshot(&store);
    assert_eq!(
        before, after,
        "replay must reconstruct projections identically"
    );
}

// ---------------------------------------------------------------------------
// Documented asymmetry: replay enriches `work_order.evidence`, the live write
// path does not. This test PINS the current behavior so it is visible and any
// future change (in either direction) is caught. See the FINDINGS report — this
// is an asymmetry in production replay code, surfaced by the snapshot test above.
// ---------------------------------------------------------------------------

#[test]
fn replay_folds_evidence_into_work_orders_unlike_the_live_path() {
    let store = SqliteStore::in_memory().unwrap();
    let wo = work_order("t/s/fold");
    store
        .append_work_order("work_order.submitted", &wo)
        .unwrap();
    let evidence = Evidence {
        kind: "command.digest".to_owned(),
        uri: "sha256:fold".to_owned(),
        captured_at: anchor(),
    };
    store.record_evidence(Some(wo.id), &evidence).unwrap();

    // Live write path: evidence is recorded in the evidence table but the work
    // order's embedded evidence vec stays empty.
    let live = store
        .get_work_order(wo.id)
        .unwrap()
        .expect("work order present");
    assert!(
        live.evidence.is_empty(),
        "live record_evidence does not fold evidence into the work order",
    );
    assert_eq!(store.list_evidence().unwrap(), vec![evidence.clone()]);

    // Replay path: the same event log folds the evidence into the work order.
    store.rebuild_work_order_projection_from_events().unwrap();
    let replayed = store
        .get_work_order(wo.id)
        .unwrap()
        .expect("work order present");
    assert_eq!(
        replayed.evidence,
        vec![evidence],
        "replay folds evidence into the work order, unlike the live path",
    );
}

// ---------------------------------------------------------------------------
// Replay does NOT re-issue side effects.
// ---------------------------------------------------------------------------

#[test]
fn replay_does_not_reissue_side_effects() {
    let store = SqliteStore::in_memory().unwrap();
    let wo = work_order("t/s/effects");
    store
        .append_work_order("work_order.submitted", &wo)
        .unwrap();

    let applied = EffectLedgerEntry {
        id: Uuid::new_v4(),
        work_order_id: wo.id,
        lease_holder: "adapter".to_owned(),
        effect_kind: "fs.write".to_owned(),
        status: EffectStatus::Applied,
        evidence_uri: Some("sha256:applied".to_owned()),
        recorded_at: anchor(),
    };
    store.record_effect(&applied).unwrap();

    let effects_before = store.list_effects().unwrap();
    assert_eq!(effects_before, vec![applied.clone()]);

    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();

    // The checkpoint itself asserts the contract.
    assert!(
        !checkpoint.side_effects_reissued,
        "replay must declare side_effects_reissued: false",
    );

    // And the ledger is reconstructed verbatim: the same single Applied effect,
    // never re-applied or duplicated, and never flipped to Replayed.
    let effects_after = store.list_effects().unwrap();
    assert_eq!(
        effects_after, effects_before,
        "the effect ledger is rebuilt verbatim, not re-issued",
    );
    assert_eq!(effects_after.len(), 1);
    assert_eq!(effects_after[0].status, EffectStatus::Applied);
}

// ---------------------------------------------------------------------------
// Same aggregate id is last-write-wins in the projection.
// ---------------------------------------------------------------------------

#[test]
fn appending_same_aggregate_id_is_last_write_wins() {
    let store = SqliteStore::in_memory().unwrap();
    let mut wo = work_order("t/s/lww");
    store
        .append_work_order("work_order.submitted", &wo)
        .unwrap();

    // Same id, advanced status + later timestamp.
    wo.status = WorkOrderStatus::Completed;
    wo.updated_at = anchor() + Duration::minutes(10);
    wo.task.payload = json!({ "subject": "t/s/lww", "rev": 2 });
    store
        .append_work_order("work_order.completed", &wo)
        .unwrap();

    // The projection collapses to a single row holding the latest state.
    let projected = store.list_work_orders().unwrap();
    assert_eq!(projected.len(), 1, "projection is keyed by aggregate id");
    assert_eq!(projected[0].status, WorkOrderStatus::Completed);
    assert_eq!(store.get_work_order(wo.id).unwrap(), Some(wo.clone()));

    // The event log, by contrast, retains BOTH events (event sourcing keeps the
    // full history; only the projection is last-write-wins).
    assert_eq!(store.event_count().unwrap(), 2);

    // Replaying from both events still lands on the latest state.
    store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(store.get_work_order(wo.id).unwrap(), Some(wo));
    assert_eq!(store.list_work_orders().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------
// events_after / event_watermark boundaries.
// ---------------------------------------------------------------------------

#[test]
fn events_after_and_watermark_respect_id_boundaries() {
    let store = SqliteStore::in_memory().unwrap();
    assert_eq!(store.event_count().unwrap(), 0);
    assert_eq!(
        store.event_watermark().unwrap(),
        0,
        "empty log watermark is 0"
    );
    assert!(store.events_after(0).unwrap().is_empty());

    let wo_a = work_order("t/s/one");
    let wo_b = work_order("t/s/two");
    let wo_c = work_order("t/s/three");
    store
        .append_work_order("work_order.submitted", &wo_a)
        .unwrap();
    store
        .append_work_order("work_order.submitted", &wo_b)
        .unwrap();
    store
        .append_work_order("work_order.submitted", &wo_c)
        .unwrap();

    assert_eq!(store.event_count().unwrap(), 3);
    let watermark = store.event_watermark().unwrap();
    assert_eq!(watermark, 3, "watermark is the max event id");

    // events_after is a strict (exclusive) lower bound on id.
    assert_eq!(
        store.events_after(0).unwrap().len(),
        3,
        "after 0 yields all"
    );
    assert_eq!(
        store.events_after(1).unwrap().len(),
        2,
        "after 1 skips id 1"
    );
    assert_eq!(
        store.events_after(watermark).unwrap().len(),
        0,
        "after the watermark yields nothing",
    );

    // Ids are strictly increasing and ordered ascending.
    let ids: Vec<i64> = store
        .events_after(0)
        .unwrap()
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, vec![1, 2, 3]);

    // A later append advances the watermark past the prior one; events_after the
    // OLD watermark surfaces exactly the new tail.
    let wo_d = work_order("t/s/four");
    store
        .append_work_order("work_order.submitted", &wo_d)
        .unwrap();
    let tail = store.events_after(watermark).unwrap();
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].id, watermark + 1);
    assert_eq!(store.event_watermark().unwrap(), watermark + 1);
}

// ---------------------------------------------------------------------------
// An unknown event_type is tolerated by replay.
// ---------------------------------------------------------------------------

#[test]
fn replay_tolerates_unknown_event_types() {
    let store = SqliteStore::in_memory().unwrap();

    // A known event so there is real projection state to preserve.
    let wo = work_order("t/s/known");
    store
        .append_work_order("work_order.submitted", &wo)
        .unwrap();

    // `append_work_order` lets the caller choose the event_type. Any value that
    // is not a recognized prefix/name is unknown to the replay matcher, so this
    // injects a genuinely unknown event type into the log via the public API.
    // Replay must skip it rather than error.
    store
        .append_work_order("totally.unknown.lifecycle.v1", &wo)
        .unwrap();

    // The unknown-typed event is in the log...
    assert_eq!(store.event_count().unwrap(), 2);

    // ...and replay completes without error, ignoring the unknown type while
    // still reconstructing the known work order.
    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 1);
    assert_eq!(store.get_work_order(wo.id).unwrap(), Some(wo));
}
