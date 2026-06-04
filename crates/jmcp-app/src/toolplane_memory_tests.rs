use super::*;
use chrono::{Duration, Utc};
use jmcp_domain::{
    Evidence, MemoryPromotionState, MemoryProposal, MemoryProposalStatus, MemoryQuarantineRequest,
    MemoryQuery, ToolCallRequest, ToolCallStatus,
};
use jmcp_store::SqliteStore;
use serde_json::json;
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

#[test]
fn quarantined_proposal_cannot_be_re_promoted() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Quarantine then promote re-entry is refused"))
        .unwrap();
    state
        .quarantine_memory_proposal(
            id,
            MemoryQuarantineRequest {
                diagnostic_class: "poisoning_suspected".to_owned(),
                evidence: source_evidence(),
            },
        )
        .unwrap();

    let error = state.promote_memory_proposal(id).unwrap_err();

    assert!(error
        .to_string()
        .contains("memory promotion blocked by counterexamples"));
    let still_quarantined = state
        .search_memory(MemoryQuery {
            query: "Quarantine then promote".to_owned(),
            scope: None,
            states: Vec::new(),
            limit: None,
        })
        .unwrap();
    assert_eq!(
        still_quarantined[0].state,
        MemoryPromotionState::Quarantined
    );
    // No promotion was recorded: the store holds no lifecycle decision and the
    // accessor still returns only the canned sample.
    assert!(state
        .promotion_decisions()
        .unwrap()
        .iter()
        .all(|decision| decision.verifier != "jmcp.memory.lifecycle"));
}

#[test]
fn promotion_is_refused_when_record_carries_counterexamples() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Counterexamples block promotion"))
        .unwrap();
    let mut record = state
        .search_memory(MemoryQuery {
            query: "Counterexamples block".to_owned(),
            scope: None,
            states: Vec::new(),
            limit: None,
        })
        .unwrap()
        .remove(0);
    record
        .counterexamples
        .push("diagnostic:contradiction_found".to_owned());
    state.record_memory_record(&record).unwrap();

    let error = state.promote_memory_proposal(id).unwrap_err();

    assert!(error
        .to_string()
        .contains("memory promotion blocked by counterexamples"));
    assert!(state
        .promotion_decisions()
        .unwrap()
        .iter()
        .all(|decision| decision.verifier != "jmcp.memory.lifecycle"));
}

#[test]
fn quarantine_requires_diagnostic_class_and_evidence() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Quarantine input guards fail closed"))
        .unwrap();

    let whitespace_class = state
        .quarantine_memory_proposal(
            id,
            MemoryQuarantineRequest {
                diagnostic_class: "   ".to_owned(),
                evidence: source_evidence(),
            },
        )
        .unwrap_err();
    assert!(whitespace_class
        .to_string()
        .contains("memory quarantine requires diagnosticClass"));

    let empty_evidence = state
        .quarantine_memory_proposal(
            id,
            MemoryQuarantineRequest {
                diagnostic_class: "poisoning_suspected".to_owned(),
                evidence: Vec::new(),
            },
        )
        .unwrap_err();
    assert!(empty_evidence
        .to_string()
        .contains("memory quarantine requires evidence"));
}

#[test]
fn promotion_requires_source_evidence_on_the_record() {
    let state = test_state();
    let id = Uuid::new_v4();
    state
        .propose_memory(proposal(id, "Promotion requires source evidence"))
        .unwrap();
    let mut record = state
        .search_memory(MemoryQuery {
            query: "Promotion requires".to_owned(),
            scope: None,
            states: Vec::new(),
            limit: None,
        })
        .unwrap()
        .remove(0);
    record.source_evidence = Vec::new();
    state.record_memory_record(&record).unwrap();

    let error = state.promote_memory_proposal(id).unwrap_err();

    assert!(error
        .to_string()
        .contains("memory promotion requires source evidence"));
    assert!(state
        .promotion_decisions()
        .unwrap()
        .iter()
        .all(|decision| decision.verifier != "jmcp.memory.lifecycle"));
}

#[test]
fn memory_query_invoke_without_query_terms_fails_invalid_input_without_search() {
    let state = test_state();
    // A persisted record proves the guard short-circuits before any search:
    // an unfiltered search would surface it, but invalid input never reaches one.
    state
        .propose_memory(proposal(
            Uuid::new_v4(),
            "Searchable record that must stay untouched",
        ))
        .unwrap();

    let observation = state
        .call_tool(
            "jmcp.memory.query",
            ToolCallRequest {
                input: json!({ "scope": "repo:jmcp", "limit": 5 }),
                reason: Some("missing query terms".to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap();

    assert_eq!(observation.status, ToolCallStatus::Failed);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("invalid_input")
    );
    assert_eq!(observation.output["accepted"], false);
    assert_eq!(observation.output["operation"], "memory.query");
    // No search ran: there is no record count or records array in the output.
    assert!(observation.output.get("count").is_none());
    assert!(observation.output.get("records").is_none());
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "broker.invalid_input"));
}
