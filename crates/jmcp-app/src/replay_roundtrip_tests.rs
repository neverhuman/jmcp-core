//! Integration-style coverage for the governed-execute replay round trip.

use super::*;
use chrono::{Duration, Utc};
use jmcp_domain::{
    ApprovalDecision, AskRequest, EscalationRequirement, ProcessObservation, ProcessStatus,
    RiskTier, SideEffectClass, ToolCallRequest, ToolCallStatus,
};
use jmcp_store::SqliteStore;
use serde_json::{json, Value};
use uuid::Uuid;

fn state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

fn request(input: Value) -> ToolCallRequest {
    ToolCallRequest {
        input,
        reason: Some("replay round-trip proof".to_owned()),
        lease_holder: None,
        idempotency_key: None,
        approval_work_order_id: None,
    }
}

fn drive_governed_execution(state: &AppState) {
    let completed = state
        .call_tool("jmcp.capabilities.refresh", request(json!({})))
        .expect("auto-allowed governed call returns an observation");
    assert_eq!(completed.status, ToolCallStatus::Completed);

    let denied = state
        .call_tool("jailgun.run", request(json!({ "task": "bounded" })))
        .expect("R4 governed call returns a denied observation");
    assert_eq!(denied.status, ToolCallStatus::Denied);
}

fn elevate_plan_create_to_r4(state: &AppState) {
    let mut card = state
        .list_capabilities()
        .unwrap()
        .into_iter()
        .find(|card| card.id == "jmcp.plan.create")
        .expect("plan.create capability");
    card.risk_tier = RiskTier::R4;
    card.side_effects = SideEffectClass::ExternalMutation;
    card.escalation = EscalationRequirement::for_risk(RiskTier::R4);
    state.record_capability_card(card).unwrap();
}

fn plan_create_input(objective: &str) -> Value {
    json!({
        "title": "",
        "objective": objective,
        "steps": []
    })
}

fn approve_plan_create(state: &AppState, input: Value, idempotency_key: &str) -> Uuid {
    let work_order = state
        .create_tool_call_approval_request(
            "jmcp.plan.create",
            ToolCallRequest {
                input,
                reason: Some("approval replay proof".to_owned()),
                lease_holder: None,
                idempotency_key: Some(idempotency_key.to_owned()),
                approval_work_order_id: None,
            },
        )
        .unwrap();
    let challenge = state
        .create_local_approval_challenge(work_order.id, "local", Some(Duration::minutes(5)))
        .unwrap();
    state
        .decide_approval_by_token(
            &challenge.token,
            crate::local_actor("local"),
            ApprovalDecision::Approved,
        )
        .unwrap();
    work_order.id
}

fn invoke_plan_create(
    state: &AppState,
    input: Value,
    idempotency_key: &str,
    approval_work_order_id: Option<Uuid>,
) -> jmcp_domain::ToolObservation {
    state
        .call_tool(
            "jmcp.plan.create",
            ToolCallRequest {
                input,
                reason: Some("approved replay proof".to_owned()),
                lease_holder: None,
                idempotency_key: Some(idempotency_key.to_owned()),
                approval_work_order_id,
            },
        )
        .unwrap()
}

fn replay_projection_snapshot(state: &AppState) -> Value {
    json!({
        "toolCalls": state.tool_calls().unwrap(),
        "effects": state.list_effects().unwrap(),
        "approvals": state.list_approvals().unwrap(),
        "processObservations": state.list_process_observations().unwrap(),
        "askResponses": state.list_ask_responses().unwrap(),
    })
}

#[test]
fn governed_execute_then_replay_preserves_tool_calls_identically() {
    let state = state();
    drive_governed_execution(&state);

    let before = state.tool_calls().expect("tool_calls before rebuild");
    assert_eq!(before["plans"].as_array().expect("plans array").len(), 2);
    assert_eq!(
        before["observations"]
            .as_array()
            .expect("observations array")
            .len(),
        2
    );
    assert_eq!(
        before["escalations"]
            .as_array()
            .expect("escalations array")
            .len(),
        1
    );

    let checkpoint = state
        .replay_from_events()
        .expect("replay_from_events rebuilds the projection");
    let after = state.tool_calls().expect("tool_calls after rebuild");

    assert_eq!(
        before, after,
        "tool_calls projection must be identical before and after replay"
    );
    assert!(checkpoint.last_event_id > 0);
}

#[test]
fn replay_summary_reports_event_count_and_stable_replay() {
    let state = state();
    drive_governed_execution(&state);

    let watermark = state.event_watermark().expect("event watermark");

    let summary_before = state.replay_summary().expect("summary before rebuild");
    assert_eq!(
        summary_before["events"].as_i64().expect("events count"),
        watermark
    );
    assert_eq!(summary_before["side_effects_reissued"], false);

    state
        .replay_from_events()
        .expect("replay_from_events rebuilds the projection");

    let summary_after = state.replay_summary().expect("summary after rebuild");
    let events_after = summary_after["events"].as_i64().expect("events after");
    assert!(events_after >= watermark);
    assert_eq!(
        summary_after["checkpoints"]
            .as_array()
            .expect("checkpoints array")
            .len(),
        1
    );
}

#[test]
fn replay_rebuild_preserves_live_toolplane_projection_surfaces() {
    let state = state();
    elevate_plan_create_to_r4(&state);
    let input = plan_create_input("Replay parity approved mutation");
    let approval_id = approve_plan_create(&state, input.clone(), "replay-parity-plan");
    let completed = invoke_plan_create(&state, input, "replay-parity-plan", Some(approval_id));
    assert_eq!(completed.status, ToolCallStatus::Completed);

    let denied = state
        .call_tool("zyal.run", request(json!({ "manifest": {} })))
        .unwrap();
    assert_eq!(denied.status, ToolCallStatus::Denied);

    state
        .record_process_observation(&ProcessObservation {
            id: Uuid::new_v4(),
            process_key: "router:replay".to_owned(),
            command: Some("jmcp replay".to_owned()),
            status: ProcessStatus::Completed,
            pty: None,
            stuck: false,
            diagnostic_class: None,
            started_at: None,
            updated_at: Utc::now(),
        })
        .unwrap();
    state
        .ask(
            AskRequest {
                question: "What owns the toolplane replay proof?".to_owned(),
                kind: None,
                subject: None,
                context: json!({}),
            },
            None,
        )
        .unwrap();

    let before = replay_projection_snapshot(&state);
    state.replay_from_events().unwrap();
    let after = replay_projection_snapshot(&state);

    assert_eq!(before, after);
}

#[test]
fn idempotent_completed_invoke_survives_replay_without_second_effect() {
    let state = state();
    elevate_plan_create_to_r4(&state);
    let input = plan_create_input("Replay idempotency approved mutation");
    let approval_id = approve_plan_create(&state, input.clone(), "approved-once");
    let first = invoke_plan_create(&state, input.clone(), "approved-once", Some(approval_id));
    assert_eq!(first.status, ToolCallStatus::Completed);
    assert_eq!(state.list_effects().unwrap().as_array().unwrap().len(), 1);

    state.replay_from_events().unwrap();
    let second = invoke_plan_create(&state, input, "approved-once", None);

    assert_eq!(first, second);
    assert_eq!(state.list_effects().unwrap().as_array().unwrap().len(), 1);
    assert_eq!(
        state.tool_calls().unwrap()["plans"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
