//! Integration-style coverage for the governed-execute replay round trip.

use super::*;
use jmcp_domain::{ToolCallRequest, ToolCallStatus};
use jmcp_store::SqliteStore;
use serde_json::{json, Value};

fn state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

fn request(input: Value) -> ToolCallRequest {
    ToolCallRequest {
        input,
        reason: Some("replay round-trip proof".to_owned()),
        lease_holder: None,
        idempotency_key: None,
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
