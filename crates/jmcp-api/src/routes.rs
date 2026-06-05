use crate::{
    jitux::*, routes_actions::*, routes_agents::*, routes_approvals::*, routes_extra::*,
    routes_finetune::*, routes_jailgun::*, routes_reachability::*, routes_toolplane::*,
    routes_voice::*, routes_voice_brain::*,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use jcp_core::Envelope;
use jmcp_app::AppState;
use jmcp_domain::SystemStatus;
use serde_json::{json, Value};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

/// `/intel/*` handlers (pre-scored system intel). Child of `routes` so it wires in
/// without touching the crate-root module list.
mod routes_intel;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/healthz", get(healthz))
        .route("/metrics", get(metrics))
        .route("/agents", get(list_agents))
        .route("/agents/:id/stream", get(agent_stream))
        .route("/jitux/sessions", post(create_jitux_session))
        .route("/jitux/sessions/:id/stream", get(jitux_session_stream))
        .route("/jitux/sessions/:id/ws", get(jitux_session_ws))
        .route("/jitux/sessions/:id/action", post(jitux_session_action))
        .route("/systems", get(systems))
        .route("/control-plane", get(control_plane))
        .route("/capabilities", get(capabilities))
        .route("/capabilities/refresh", post(refresh_capabilities))
        .route("/toolplane/readiness", get(toolplane_readiness))
        .route("/mcp/:backend/tools", get(mcp_backend_tools))
        .route(
            "/mcp/:backend/tools/:tool/call",
            post(mcp_backend_tool_call),
        )
        .route("/tools/:id/dry-run", post(dry_run_tool))
        .route("/tools/:id/approval-request", post(request_tool_approval))
        .route("/tools/:id/call", post(call_tool))
        .route("/tool-calls", get(tool_calls))
        .route("/ask", post(ask))
        .route("/ask/code", post(ask_code))
        .route("/plans", get(list_plans).post(create_plan))
        .route("/plans/:id/execute", post(execute_plan))
        .route("/plans/:id/stream", get(stream_plan))
        .route("/plans/:id/cancel", post(cancel_plan))
        .route("/memory/query", post(query_memory))
        .route("/memory/search", post(search_memory))
        .route("/memory/context-pack", post(memory_context_pack))
        .route("/memory/maintenance/run", post(run_memory_maintenance))
        .route(
            "/memory/proposals",
            get(memory_proposals).post(propose_memory),
        )
        .route(
            "/memory/proposals/:id/promote",
            post(promote_memory_proposal),
        )
        .route(
            "/memory/proposals/:id/quarantine",
            post(quarantine_memory_proposal),
        )
        .route("/zyal/status", get(zyal_status))
        .route("/zyal/manifests", get(zyal_manifests))
        .route("/zyal/manifests/:id", get(zyal_manifest))
        .route("/zyal/manifests/:id/plan", post(plan_zyal_manifest))
        .route("/zyal/manifests/:id/run", post(run_zyal_manifest))
        .route("/jailgun/status", get(jailgun_status))
        .route("/jailgun/setup", post(jailgun_setup))
        .route(
            "/process-observations",
            get(process_observations).post(record_process_observation),
        )
        .route(
            "/agent-sessions",
            get(agent_sessions).post(record_agent_session),
        )
        .route(
            "/agent-sessions/:id/frames",
            post(record_agent_session_frame),
        )
        .route("/agent-sessions/:id/stream", get(stream_agent_session))
        .route("/agent-sessions/:id/ws", get(ws_agent_session))
        .route("/streams/status", get(streams_status))
        .route("/streams/producers", get(streams_producers))
        .route("/fleet-board", get(fleet_board))
        .route("/microtasks", get(microtasks))
        .route("/microtasks/queue", get(microtask_queue))
        .route("/microtasks/:id/submit", post(submit_microtask))
        .route("/autonomous-actions", get(autonomous_actions))
        .route(
            "/autonomous-actions/:id/submit",
            post(submit_autonomous_action),
        )
        .route(
            "/autonomous-actions/:id/queue-microtasks",
            post(queue_autonomous_action_microtasks),
        )
        .route("/work-orders", post(submit).get(list))
        .route("/work-orders/:id", get(work_order))
        .route("/approvals", get(approvals))
        .route(
            "/approval-challenges",
            get(approval_challenges).post(create_approval_challenge),
        )
        .route("/approvals/approve", post(approve_token))
        .route("/approvals/deny", post(deny_token))
        .route("/approvals/decisions", post(decide_token))
        .route("/leases", get(leases))
        .route("/evidence", get(evidence))
        .route(
            "/voice-sessions",
            get(voice_sessions).post(record_voice_session),
        )
        .route("/voice/turns", get(voice_turns).post(submit_voice_turn))
        .route("/voice/turns/:id", get(voice_turn))
        .route("/voice/turns/:id/corrections", post(correct_voice_turn))
        .route(
            "/voice/lexicon",
            get(voice_lexicon).put(replace_voice_lexicon),
        )
        .route("/voice/metrics", get(voice_metrics))
        .route("/voice/brain/sessions", post(create_brain_session))
        .route("/voice/brain/sessions/:id", get(get_brain_session))
        .route("/voice/brain/sessions/:id/turns", post(run_brain_turn))
        .route(
            "/voice/brain/sessions/:id/stream",
            get(brain_session_stream),
        )
        .route(
            "/voice/brain/persona",
            get(list_personas).post(propose_persona),
        )
        .route("/voice/brain/persona/:id/promote", post(promote_persona))
        .route(
            "/voice-text",
            get(voice_sessions).post(record_voice_session),
        )
        .route(
            "/attention-packets",
            get(attention_inbox).post(record_attention_packet),
        )
        .route(
            "/attention-inbox",
            get(attention_inbox).post(record_attention_packet),
        )
        .route(
            "/attention",
            get(attention_inbox).post(record_attention_packet),
        )
        .route(
            "/memory-records",
            get(memory_records).post(record_memory_record),
        )
        .route(
            "/memory-proposals",
            get(memory_records).post(record_memory_record),
        )
        .route("/memory", get(memory_records).post(record_memory_record))
        .route(
            "/finetune/candidates",
            get(fine_tune_candidates).post(record_fine_tune_candidate),
        )
        .route("/finetune/datasets/export", post(export_dataset_manifest))
        .route("/finetune/kpis", get(fine_tune_kpis))
        .route(
            "/inventory-cards",
            get(inventory_cards).post(record_inventory_card),
        )
        .route(
            "/inventory",
            get(inventory_cards).post(record_inventory_card),
        )
        .route(
            "/promotion-decisions",
            get(promotion_decisions).post(record_promotion_decision),
        )
        .route("/universe", get(universe))
        .route(
            "/incidents",
            get(incident_records).post(record_incident_record),
        )
        .route("/adapters", get(adapters))
        .route("/ecosystem", get(ecosystem))
        .route("/effects", get(effects))
        .route("/replay", get(replay).post(replay_now))
        .route("/events", get(events))
        .route("/intel/digest", get(routes_intel::intel_digest))
        .route("/intel/catalog", get(routes_intel::intel_catalog))
        .route("/intel/query", post(routes_intel::intel_query))
        .route("/intel/:subject", get(routes_intel::intel_subject))
        .with_state(state)
        .layer(CorsLayer::permissive())
}

async fn health(State(state): State<AppState>) -> Json<Value> {
    let systems = blocking_systems(state).await.unwrap_or_default();
    Json(json!({
        "ok": true,
        "system": "JMCP",
        "protocol": jcp_core::JCP_VERSION,
        "systems": systems,
    }))
}

async fn submit(
    State(state): State<AppState>,
    Json(envelope): Json<Envelope>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let work_order = state
        .submit_envelope(envelope)
        .map_err(|err| (axum::http::StatusCode::BAD_REQUEST, err.to_string()))?;
    Ok(Json(json!(work_order)))
}

async fn list(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let work_orders = state.list_work_orders().map_err(|err| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            err.to_string(),
        )
    })?;
    Ok(Json(json!(work_orders)))
}

async fn work_order(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let work_order = state
        .work_order(id)
        .map_err(internal_error)?
        .ok_or((StatusCode::NOT_FOUND, format!("work order not found: {id}")))?;
    Ok(Json(json!(work_order)))
}

async fn systems(State(state): State<AppState>) -> Json<Value> {
    let systems = blocking_systems(state).await.unwrap_or_default();
    Json(json!(systems))
}

async fn leases(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let leases = state.list_leases().map_err(internal_error)?;
    Ok(Json(json!(leases)))
}

async fn evidence(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let evidence = state.list_evidence().map_err(internal_error)?;
    Ok(Json(json!(evidence)))
}

pub(crate) fn internal_error(err: impl std::fmt::Display) -> (axum::http::StatusCode, String) {
    (
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        err.to_string(),
    )
}

pub(crate) fn bad_request(err: impl std::fmt::Display) -> (axum::http::StatusCode, String) {
    (axum::http::StatusCode::BAD_REQUEST, err.to_string())
}

async fn blocking_systems(state: AppState) -> Result<Vec<SystemStatus>, anyhow::Error> {
    tokio::task::spawn_blocking(move || state.systems())
        .await
        .map_err(|err| anyhow::anyhow!("systems health task failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmcp_store::SqliteStore;

    fn test_state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[tokio::test]
    async fn work_order_route_returns_not_found_for_unknown_id() {
        let error = work_order(State(test_state()), Path(Uuid::new_v4()))
            .await
            .unwrap_err();

        assert_eq!(error.0, StatusCode::NOT_FOUND);
        assert!(error.1.contains("work order not found"));
    }
}
