use crate::routes::{bad_request, internal_error};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use jmcp_app::AppState;
use jmcp_domain::{MemoryProposal, MemoryQuarantineRequest, MemoryQuery};
use serde_json::{json, Value};
use uuid::Uuid;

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
