use super::*;
use chrono::Utc;
use jmcp_domain::{
    Evidence, MemoryProposal, MemoryProposalStatus, PlanRequest, PlanStatus, PlanStepStatus,
    ToolCallRequest, ToolCallStatus,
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
        uri: "jmcp://broker/unit".to_owned(),
        captured_at: Utc::now(),
    }]
}

fn proposal(lesson: &str) -> MemoryProposal {
    MemoryProposal {
        id: Uuid::new_v4(),
        lesson: lesson.to_owned(),
        scope: "repo:jmcp".to_owned(),
        source_evidence: source_evidence(),
        status: MemoryProposalStatus::Proposed,
        zyal_memory_kind: None,
        created_at: Utc::now(),
    }
}

#[test]
fn memory_query_invoke_returns_real_records_and_persists_observation() {
    let state = test_state();
    state
        .propose_memory(proposal("Broker tests query real memory records"))
        .unwrap();

    let observation = state
        .call_tool(
            "jmcp.memory.query",
            ToolCallRequest {
                input: json!({ "query": "Broker tests", "limit": 5 }),
                reason: Some("unit proof".to_owned()),
                lease_holder: None,
                idempotency_key: None,
            },
        )
        .unwrap();

    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "memory.query");
    assert_eq!(observation.output["count"], 1);
    assert_eq!(observation.output["requestReason"], "unit proof");
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "memory.query"));
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["plans"].as_array().unwrap().len(), 1);
    assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
    assert!(calls["escalations"].as_array().unwrap().is_empty());
}

#[test]
fn unwired_read_only_runtime_records_failed_observation() {
    let state = test_state();

    let observation = state
        .call_tool(
            "jeryu.codegraph.query",
            ToolCallRequest {
                input: json!({ "question": "Where is broker execution wired?" }),
                reason: None,
                lease_holder: None,
                idempotency_key: None,
            },
        )
        .unwrap();

    assert_eq!(observation.status, ToolCallStatus::Failed);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("runtime_not_wired")
    );
    assert_eq!(observation.output["accepted"], false);
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "broker.runtime.missing"));
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
    assert!(calls["escalations"].as_array().unwrap().is_empty());
}

#[test]
fn high_risk_capability_is_denied_before_provider_execution() {
    let state = test_state();

    let observation = state
        .call_tool(
            "zyal.run",
            ToolCallRequest {
                input: json!({ "manifest": {} }),
                reason: Some("must be gated".to_owned()),
                lease_holder: None,
                idempotency_key: None,
            },
        )
        .unwrap();

    assert_eq!(observation.status, ToolCallStatus::Denied);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("approval_required")
    );
    assert_eq!(observation.output["accepted"], false);
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["escalations"].as_array().unwrap().len(), 1);
}

#[test]
fn plan_execution_fails_at_unwired_codegraph_runtime() {
    let state = test_state();
    let plan = state
        .create_plan(PlanRequest {
            title: String::new(),
            objective: "Trace repo code ownership".to_owned(),
            steps: Vec::new(),
            risk_tier: None,
        })
        .unwrap();

    let executed = state.execute_plan(plan.id).unwrap();

    assert_eq!(executed.status, PlanStatus::Failed);
    assert_eq!(executed.nodes[0].status, PlanStepStatus::Completed);
    assert_eq!(executed.nodes[1].status, PlanStepStatus::Failed);
    assert_eq!(executed.nodes[2].status, PlanStepStatus::Ready);
    let calls = state.tool_calls().unwrap();
    let observations = calls["observations"].as_array().unwrap();
    assert_eq!(observations.len(), 2);
    assert!(observations
        .iter()
        .any(|observation| observation["diagnosticClass"] == "runtime_not_wired"));
}
