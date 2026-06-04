use chrono::{Duration, Utc};
use jmcp_domain::{
    Evidence, MemoryContextItem, MemoryContextPack, MemoryMaintenanceReport, MemoryPromotionState,
    MemoryProposal, MemoryProposalStatus, MemoryQuarantineRecord, MemoryRecord,
};
use uuid::Uuid;

use crate::SqliteStore;

fn evidence() -> Vec<Evidence> {
    vec![Evidence {
        kind: "unit".to_owned(),
        uri: "jmcp://store/memory".to_owned(),
        captured_at: Utc::now(),
    }]
}

fn memory_record(id: Uuid, state: MemoryPromotionState, lesson: &str) -> MemoryRecord {
    MemoryRecord {
        id,
        lesson: lesson.to_owned(),
        scope: "repo:jmcp".to_owned(),
        source_evidence: evidence(),
        freshness: format!("{state:?}").to_lowercase(),
        counterexamples: Vec::new(),
        poisoning_checks: vec!["source-evidence-present".to_owned()],
        promotion_policy: "jmcp".to_owned(),
        state,
        expires_at: Some(Utc::now() + Duration::days(1)),
        created_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

#[test]
fn memory_lifecycle_records_replay_after_projection_rebuild() {
    let store = SqliteStore::in_memory().unwrap();
    let promoted_id = Uuid::new_v4();
    let quarantined_id = Uuid::new_v4();
    let expired_id = Uuid::new_v4();
    let promoted = memory_record(
        promoted_id,
        MemoryPromotionState::Promoted,
        "Promoted replay memory",
    );
    let quarantined = memory_record(
        quarantined_id,
        MemoryPromotionState::Quarantined,
        "Quarantined replay memory",
    );
    let expired = memory_record(
        expired_id,
        MemoryPromotionState::Expired,
        "Expired replay memory",
    );
    let proposal = MemoryProposal {
        id: promoted_id,
        lesson: promoted.lesson.clone(),
        scope: promoted.scope.clone(),
        source_evidence: promoted.source_evidence.clone(),
        status: MemoryProposalStatus::Accepted,
        zyal_memory_kind: None,
        created_at: promoted.created_at,
    };
    let quarantine = MemoryQuarantineRecord {
        id: Uuid::new_v4(),
        memory_id: quarantined_id,
        diagnostic_class: "poisoning_suspected".to_owned(),
        evidence: evidence(),
        created_at: Utc::now(),
    };
    let context_pack = MemoryContextPack {
        id: Uuid::new_v4(),
        query: jmcp_domain::MemoryQuery {
            query: "replay".to_owned(),
            scope: Some("repo:jmcp".to_owned()),
            states: Vec::new(),
            limit: Some(5),
        },
        memories: vec![MemoryContextItem {
            id: promoted_id,
            lesson: promoted.lesson.clone(),
            scope: promoted.scope.clone(),
            source_evidence: promoted.source_evidence.clone(),
            freshness: promoted.freshness.clone(),
            state: promoted.state,
        }],
        evidence: evidence(),
        created_at: Utc::now(),
    };
    let maintenance = MemoryMaintenanceReport {
        id: Uuid::new_v4(),
        expired: vec![expired_id],
        evidence: evidence(),
        created_at: Utc::now(),
    };

    store.record_memory_record(&promoted).unwrap();
    store.record_memory_record(&quarantined).unwrap();
    store.record_memory_record(&expired).unwrap();
    store.record_memory_proposal(&proposal).unwrap();
    store.record_memory_quarantine(&quarantine).unwrap();
    store.record_memory_context_pack(&context_pack).unwrap();
    store
        .record_memory_maintenance_report(&maintenance)
        .unwrap();

    store.rebuild_work_order_projection_from_events().unwrap();

    let records = store.list_memory_records().unwrap();
    assert!(records.iter().any(|record| {
        record.id == promoted_id && record.state == MemoryPromotionState::Promoted
    }));
    assert!(records.iter().any(|record| {
        record.id == quarantined_id && record.state == MemoryPromotionState::Quarantined
    }));
    assert!(records
        .iter()
        .any(|record| record.id == expired_id && record.state == MemoryPromotionState::Expired));
    assert_eq!(store.list_memory_proposals().unwrap(), vec![proposal]);
    assert_eq!(store.list_memory_quarantines().unwrap(), vec![quarantine]);
    assert_eq!(
        store.list_memory_context_packs().unwrap(),
        vec![context_pack]
    );
    assert_eq!(
        store.list_memory_maintenance_reports().unwrap(),
        vec![maintenance]
    );
}
