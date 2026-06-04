use super::*;
use jmcp_domain::{PlanRequest, PlanStatus, PlanStepStatus, RiskTier};
use jmcp_store::SqliteStore;

fn test_state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

fn create_plan_for(state: &AppState, objective: &str) -> PlanDAG {
    state
        .create_plan(PlanRequest {
            title: String::new(),
            objective: objective.to_owned(),
            steps: Vec::new(),
            risk_tier: None,
        })
        .unwrap()
}

#[test]
fn executes_auto_nodes_and_records_plan_observations() {
    let state = test_state();
    let plan = create_plan_for(&state, "Trace repo code ownership");

    let executed = state.execute_plan(plan.id).unwrap();

    assert_eq!(executed.status, PlanStatus::Completed);
    assert!(executed
        .nodes
        .iter()
        .all(|node| node.status == PlanStepStatus::Completed));
    let calls = state.tool_calls().unwrap();
    let observations = calls["observations"].as_array().unwrap();
    assert_eq!(observations.len(), 3);
    assert!(observations
        .iter()
        .all(|observation| observation["planId"] == plan.id.to_string()));
    let mut node_ids = observations
        .iter()
        .map(|observation| observation["planNodeId"].as_str().unwrap())
        .collect::<Vec<_>>();
    node_ids.sort_unstable();
    assert_eq!(node_ids, vec!["step-1", "step-2", "step-3"]);
}

#[test]
fn execution_stops_before_approval_gated_node_and_records_escalation() {
    let state = test_state();
    let plan = create_plan_for(&state, "Synthesize a release strategy across evidence");

    let executed = state.execute_plan(plan.id).unwrap();

    assert_eq!(executed.status, PlanStatus::Denied);
    assert_eq!(executed.risk_tier, RiskTier::R4);
    assert_eq!(executed.nodes[0].status, PlanStepStatus::Completed);
    assert_eq!(executed.nodes[1].status, PlanStepStatus::Completed);
    assert_eq!(executed.nodes[2].status, PlanStepStatus::Blocked);
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["observations"].as_array().unwrap().len(), 2);
    assert_eq!(calls["escalations"].as_array().unwrap().len(), 1);

    let event_names = state
        .plan_stream_events(plan.id)
        .unwrap()
        .into_iter()
        .map(|event| event.0)
        .collect::<Vec<_>>();
    assert!(event_names.contains(&"jmcp.plan.observation".to_owned()));
    assert!(event_names.contains(&"jmcp.plan.escalation".to_owned()));
    assert_eq!(event_names.last().unwrap(), "jmcp.plan.terminal");
}

#[test]
fn cancellation_marks_unfinished_nodes_cancelled() {
    let state = test_state();
    let plan = create_plan_for(&state, "Trace repo code ownership");

    let cancelled = state.cancel_plan(plan.id).unwrap();

    assert_eq!(cancelled.status, PlanStatus::Cancelled);
    assert!(cancelled
        .nodes
        .iter()
        .all(|node| node.status == PlanStepStatus::Cancelled));
    let stored = state
        .list_plans()
        .unwrap()
        .into_iter()
        .find(|stored| stored.id == plan.id)
        .unwrap();
    assert_eq!(stored.status, PlanStatus::Cancelled);
}
