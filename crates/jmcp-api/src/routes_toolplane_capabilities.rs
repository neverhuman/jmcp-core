use crate::routes::{bad_request, internal_error};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use jmcp_app::AppState;
use jmcp_domain::ToolCallRequest;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Default, Deserialize)]
pub(crate) struct CapabilityQuery {
    refresh: Option<bool>,
}

pub(crate) async fn capabilities(
    State(state): State<AppState>,
    Query(query): Query<CapabilityQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cards = if query.refresh.unwrap_or(false) {
        state.refresh_capabilities()
    } else {
        state.list_capabilities()
    }
    .map_err(internal_error)?;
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
    let observation = tokio::task::spawn_blocking(move || state.dry_run_tool(&id, request))
        .await
        .map_err(internal_error)?
        .map_err(bad_request)?;
    Ok(Json(json!(observation)))
}

pub(crate) async fn call_tool(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ToolCallRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let observation = tokio::task::spawn_blocking(move || state.call_tool(&id, request))
        .await
        .map_err(internal_error)?
        .map_err(bad_request)?;
    Ok(Json(json!(observation)))
}

pub(crate) async fn request_tool_approval(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ToolCallRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let work_order =
        tokio::task::spawn_blocking(move || state.create_tool_call_approval_request(&id, request))
            .await
            .map_err(internal_error)?
            .map_err(bad_request)?;
    Ok(Json(json!(work_order)))
}

pub(crate) async fn tool_calls(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(state.tool_calls().map_err(internal_error)?))
}
