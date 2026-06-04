use super::*;
use chrono::{Duration, Utc};
use jmcp_domain::{
    Evidence, MemoryPromotionState, MemoryProposal, MemoryProposalStatus, MemoryQuarantineRequest,
    MemoryQuery,
};
use jmcp_store::SqliteStore;
use uuid::Uuid;

fn test_state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

fn source_evidence() -> Vec<Evidence> {
    vec![Evidence {
        kind: "unit".to_owned(),
        uri: "jmcp://memory/unit".to_owned(),
        captured_at: Utc::now(),
    }]
}

fn proposal(id: Uuid, lesson: &str) -> MemoryProposal {
    MemoryProposal {
        id,
        lesson: lesson.to_owned(),
        scope: "repo:jmcp".to_owned(),
        source_evidence: source_evidence(),
        status: MemoryProposalStatus::Proposed,
        zyal_memory_kind: None,
        created_at: Utc::now(),
    }
}

#[test]
fn promotes_proposal_with_evidence_and_checks() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Planner tests are offline"))
        .unwrap();

    let promoted = state.promote_memory_proposal(id).unwrap();

    assert_eq!(promoted.state, MemoryPromotionState::Promoted);
    assert!(promoted.expires_at.is_none());
    assert!(promoted
        .poisoning_checks
        .contains(&"contradiction-check:none".to_owned()));
    assert_eq!(
        state.list_memory_proposals().unwrap()[0].status,
        MemoryProposalStatus::Accepted
    );
    assert_eq!(state.promotion_decisions().unwrap().len(), 1);
}

#[test]
fn quarantines_memory_with_diagnostic_evidence() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Suspicious memory payload"))
        .unwrap();

    let quarantine = state
        .quarantine_memory_proposal(
            id,
            MemoryQuarantineRequest {
                diagnostic_class: "poisoning_suspected".to_owned(),
                evidence: source_evidence(),
            },
        )
        .unwrap();

    assert_eq!(quarantine.memory_id, id);
    assert_eq!(quarantine.diagnostic_class, "poisoning_suspected");
    assert_eq!(
        state
            .search_memory(MemoryQuery {
                query: "Suspicious".to_owned(),
                scope: None,
                states: vec![MemoryPromotionState::Quarantined],
                limit: None,
            })
            .unwrap()[0]
            .state,
        MemoryPromotionState::Quarantined
    );
}

#[test]
fn context_pack_returns_scoped_memory_with_evidence() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Context packs include source evidence"))
        .unwrap();
    state.promote_memory_proposal(id).unwrap();

    let pack = state
        .memory_context_pack(MemoryQuery {
            query: "Context packs".to_owned(),
            scope: Some("repo:jmcp".to_owned()),
            states: vec![MemoryPromotionState::Promoted],
            limit: Some(5),
        })
        .unwrap();

    assert_eq!(pack.memories.len(), 1);
    assert_eq!(pack.memories[0].id, id);
    assert!(!pack.memories[0].source_evidence.is_empty());
    assert_eq!(pack.memories[0].state, MemoryPromotionState::Promoted);
}

#[test]
fn maintenance_expires_old_proposed_memory() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Old proposed memory expires"))
        .unwrap();
    let mut record = state
        .search_memory(MemoryQuery {
            query: "Old proposed".to_owned(),
            scope: None,
            states: Vec::new(),
            limit: None,
        })
        .unwrap()
        .remove(0);
    record.expires_at = Some(Utc::now() - Duration::days(1));
    state.record_memory_record(&record).unwrap();

    let report = state.run_memory_maintenance().unwrap();

    assert_eq!(report.expired, vec![id]);
    let expired = state
        .search_memory(MemoryQuery {
            query: "Old proposed".to_owned(),
            scope: None,
            states: vec![MemoryPromotionState::Expired],
            limit: None,
        })
        .unwrap();
    assert_eq!(expired[0].state, MemoryPromotionState::Expired);
}
