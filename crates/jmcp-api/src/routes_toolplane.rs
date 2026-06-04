use crate::routes::{bad_request, internal_error};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, Sse},
    Json,
};
use jmcp_app::AppState;
use jmcp_domain::{
    AskKind, AskRequest, MemoryProposal, MemoryQuarantineRequest, MemoryQuery, PlanRequest,
    ProcessObservation, ToolCallRequest,
};
use serde_json::{json, Value};
use std::convert::Infallible;
use uuid::Uuid;

pub(crate) async fn capabilities(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cards = state.list_capabilities().map_err(internal_error)?;
    Ok(Json(json!(cards)))
}

pub(crate) async fn refresh_capabilities(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cards = state.refresh_capabilities().map_err(internal_error)?;
    Ok(Json(json!(cards)))
}

pub(crate) async fn dry_run_tool(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ToolCallRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let observation = state.dry_run_tool(&id, request).map_err(bad_request)?;
    Ok(Json(json!(observation)))
}

pub(crate) async fn call_tool(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ToolCallRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let observation = state.call_tool(&id, request).map_err(bad_request)?;
    Ok(Json(json!(observation)))
}

pub(crate) async fn tool_calls(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(state.tool_calls().map_err(internal_error)?))
}

pub(crate) async fn ask(
    State(state): State<AppState>,
    Json(request): Json<AskRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let response = state.ask(request, None).map_err(bad_request)?;
    Ok(Json(json!(response)))
}

pub(crate) async fn ask_code(
    State(state): State<AppState>,
    Json(request): Json<AskRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let response = state
        .ask(request, Some(AskKind::Code))
        .map_err(bad_request)?;
    Ok(Json(json!(response)))
}

pub(crate) async fn list_plans(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let plans = state.list_plans().map_err(internal_error)?;
    Ok(Json(json!(plans)))
}

pub(crate) async fn create_plan(
    State(state): State<AppState>,
    Json(request): Json<PlanRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let plan = state.create_plan(request).map_err(bad_request)?;
    Ok(Json(json!(plan)))
}

pub(crate) async fn execute_plan(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let plan = state.execute_plan(id).map_err(bad_request)?;
    Ok(Json(json!(plan)))
}

pub(crate) async fn cancel_plan(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let plan = state.cancel_plan(id).map_err(bad_request)?;
    Ok(Json(json!(plan)))
}

pub(crate) async fn stream_plan(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let events = state.plan_stream_events(id).unwrap_or_else(|err| {
        vec![(
            "jmcp.plan.error".to_owned(),
            json!({ "error": err.to_string() }),
        )]
    });
    Sse::new(tokio_stream::iter(events.into_iter().map(
        |(event_name, data)| {
            let data = serde_json::to_string(&data)
                .unwrap_or_else(|err| json!({ "error": err.to_string() }).to_string());
            Ok(Event::default().event(event_name).data(data))
        },
    )))
}

pub(crate) async fn query_memory(
    State(state): State<AppState>,
    Json(query): Json<MemoryQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let records = state.query_memory(query).map_err(bad_request)?;
    Ok(Json(json!(records)))
}

pub(crate) async fn search_memory(
    State(state): State<AppState>,
    Json(query): Json<MemoryQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let records = state.search_memory(query).map_err(bad_request)?;
    Ok(Json(json!(records)))
}

pub(crate) async fn memory_proposals(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let proposals = state.list_memory_proposals().map_err(internal_error)?;
    Ok(Json(json!(proposals)))
}

pub(crate) async fn propose_memory(
    State(state): State<AppState>,
    Json(proposal): Json<MemoryProposal>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let proposal = state.propose_memory(proposal).map_err(bad_request)?;
    Ok(Json(json!(proposal)))
}

pub(crate) async fn promote_memory_proposal(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let record = state.promote_memory_proposal(id).map_err(bad_request)?;
    Ok(Json(json!(record)))
}

pub(crate) async fn quarantine_memory_proposal(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(request): Json<MemoryQuarantineRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let quarantine = state
        .quarantine_memory_proposal(id, request)
        .map_err(bad_request)?;
    Ok(Json(json!(quarantine)))
}

pub(crate) async fn memory_context_pack(
    State(state): State<AppState>,
    Json(query): Json<MemoryQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pack = state.memory_context_pack(query).map_err(bad_request)?;
    Ok(Json(json!(pack)))
}

pub(crate) async fn run_memory_maintenance(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let report = state.run_memory_maintenance().map_err(bad_request)?;
    Ok(Json(json!(report)))
}

pub(crate) async fn zyal_status(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(state.zyal_status().map_err(internal_error)?))
}

pub(crate) async fn process_observations(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let observations = state.list_process_observations().map_err(internal_error)?;
    Ok(Json(json!(observations)))
}

pub(crate) async fn record_process_observation(
    State(state): State<AppState>,
    Json(observation): Json<ProcessObservation>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let observation = state
        .record_process_observation(&observation)
        .map_err(internal_error)?;
    Ok(Json(json!(observation)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::header, response::IntoResponse};
    use chrono::Utc;
    use jmcp_domain::{Evidence, MemoryPromotionState, MemoryProposalStatus};
    use jmcp_store::SqliteStore;
    use serde_json::json;

    fn test_state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[tokio::test]
    async fn capabilities_route_includes_core_broker_cards() {
        let Json(value) = capabilities(State(test_state())).await.unwrap();
        let cards = value.as_array().expect("capabilities array");
        assert!(cards
            .iter()
            .any(|card| card["id"] == "jeryu.codegraph.query"));
        assert!(cards.iter().any(|card| card["id"] == "zyal.run"));
        assert!(cards
            .iter()
            .any(|card| card["id"] == "zyal.manifest.repo-bank-bug-scan.run"));
        assert!(cards.iter().any(|card| card["id"] == "veox.status"));
    }

    #[tokio::test]
    async fn ask_code_route_persists_jeryu_route_observation() {
        let state = test_state();
        let Json(value) = ask_code(
            State(state.clone()),
            Json(AskRequest {
                question: "What can you tell me about dispatch in the code?".to_owned(),
                kind: None,
                subject: None,
                context: json!({}),
            }),
        )
        .await
        .unwrap();

        assert_eq!(value["route"]["primary"], "jeryu.codegraph.query");
        let calls = state.tool_calls().unwrap();
        assert_eq!(calls["plans"].as_array().unwrap().len(), 1);
        assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn high_risk_tool_call_is_denied_and_escalated() {
        let state = test_state();
        let Json(value) = call_tool(
            State(state.clone()),
            Path("zyal.run".to_owned()),
            Json(ToolCallRequest {
                input: json!({ "manifest": {} }),
                reason: Some("test".to_owned()),
                lease_holder: None,
                idempotency_key: None,
            }),
        )
        .await
        .unwrap();

        assert_eq!(value["status"], "denied");
        let calls = state.tool_calls().unwrap();
        assert_eq!(calls["escalations"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn plan_stream_route_returns_sse_response() {
        let state = test_state();
        let Json(value) = create_plan(
            State(state.clone()),
            Json(PlanRequest {
                title: String::new(),
                objective: "Trace repo code ownership".to_owned(),
                steps: Vec::new(),
                risk_tier: None,
            }),
        )
        .await
        .unwrap();
        let id = Uuid::parse_str(value["id"].as_str().unwrap()).unwrap();
        state.execute_plan(id).unwrap();

        let response = stream_plan(State(state), Path(id)).await.into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains("text/event-stream"));
    }

    #[tokio::test]
    async fn memory_lifecycle_routes_promote_and_pack_context() {
        let state = test_state();
        let proposal = memory_proposal("Route memory can be promoted");
        let id = proposal.id;

        let _ = propose_memory(State(state.clone()), Json(proposal))
            .await
            .unwrap();
        let Json(search) = search_memory(
            State(state.clone()),
            Json(MemoryQuery {
                query: "promoted".to_owned(),
                scope: None,
                states: Vec::new(),
                limit: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(search.as_array().unwrap().len(), 1);

        let Json(promoted) = promote_memory_proposal(State(state.clone()), Path(id))
            .await
            .unwrap();
        assert_eq!(promoted["state"], "promoted");

        let Json(pack) = memory_context_pack(
            State(state.clone()),
            Json(MemoryQuery {
                query: "Route memory".to_owned(),
                scope: Some("repo:jmcp".to_owned()),
                states: vec![MemoryPromotionState::Promoted],
                limit: Some(5),
            }),
        )
        .await
        .unwrap();
        assert_eq!(pack["memories"].as_array().unwrap().len(), 1);

        let Json(report) = run_memory_maintenance(State(state)).await.unwrap();
        assert!(report["expired"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn memory_quarantine_route_records_diagnostics() {
        let state = test_state();
        let proposal = memory_proposal("Quarantine route memory");
        let id = proposal.id;
        let _ = propose_memory(State(state.clone()), Json(proposal))
            .await
            .unwrap();

        let Json(quarantine) = quarantine_memory_proposal(
            State(state),
            Path(id),
            Json(MemoryQuarantineRequest {
                diagnostic_class: "poisoning_suspected".to_owned(),
                evidence: memory_evidence(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(quarantine["memoryId"], id.to_string());
        assert_eq!(quarantine["diagnosticClass"], "poisoning_suspected");
    }

    fn memory_proposal(lesson: &str) -> MemoryProposal {
        MemoryProposal {
            id: Uuid::new_v4(),
            lesson: lesson.to_owned(),
            scope: "repo:jmcp".to_owned(),
            source_evidence: memory_evidence(),
            status: MemoryProposalStatus::Proposed,
            zyal_memory_kind: None,
            created_at: Utc::now(),
        }
    }

    fn memory_evidence() -> Vec<Evidence> {
        vec![Evidence {
            kind: "unit".to_owned(),
            uri: "jmcp://memory/routes".to_owned(),
            captured_at: Utc::now(),
        }]
    }
}
