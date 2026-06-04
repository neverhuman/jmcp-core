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
fn projection_snapshot(store: &SqliteStore) -> Snapshot {
    Snapshot {
        work_orders: sorted_work_orders(store),
        leases: store.list_leases().unwrap(),
        approvals: store.list_approvals().unwrap(),
        evidence: store.list_evidence().unwrap(),
        effects: store.list_effects().unwrap(),
    }
}

fn sorted_work_orders(store: &SqliteStore) -> Vec<WorkOrder> {
    let mut work_orders = store.list_work_orders().unwrap();
    work_orders.sort_by(|left, right| left.id.cmp(&right.id));
    work_orders
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    work_orders: Vec<WorkOrder>,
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

#[test]
fn replay_reconstructs_microtask_lifecycle_snapshots() {
    let store = SqliteStore::in_memory().unwrap();
    let mut leased = work_order("t/s/microtask");
    let submitted = leased.clone();
    let _lease = leased.lease("worker", Duration::minutes(5)).unwrap();
    let mut completed = leased.clone();
    completed.add_evidence("microtask.output", "sha256:microtask");
    completed.complete().unwrap();

    store
        .append_work_order("work_order.submitted", &submitted)
        .unwrap();
    store
        .append_work_order("microtask.leased", &leased)
        .unwrap();
    store
        .append_work_order("microtask.completed", &completed)
        .unwrap();

    assert_eq!(
        store.get_work_order(completed.id).unwrap(),
        Some(completed.clone())
    );
    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 1);
    assert_eq!(store.get_work_order(completed.id).unwrap(), Some(completed));
}

// ---------------------------------------------------------------------------
// Live writes and replay both fold evidence into `work_order.evidence`.
// ---------------------------------------------------------------------------

#[test]
fn live_and_replay_fold_evidence_into_work_orders_once() {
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
    store.record_evidence(Some(wo.id), &evidence).unwrap();

    let live = store
        .get_work_order(wo.id)
        .unwrap()
        .expect("work order present");
    assert_eq!(
        live.evidence,
        vec![evidence.clone()],
        "live record_evidence folds evidence into the work order once",
    );
    assert_eq!(
        store.list_evidence().unwrap(),
        vec![evidence.clone(), evidence.clone()],
        "the evidence table keeps each recorded evidence event",
    );

    store.rebuild_work_order_projection_from_events().unwrap();
    let replayed = store
        .get_work_order(wo.id)
        .unwrap()
        .expect("work order present");
    assert_eq!(
        replayed.evidence,
        vec![evidence],
        "replay and live projections both fold evidence by URI once",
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
