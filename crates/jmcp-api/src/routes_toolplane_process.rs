use crate::routes::internal_error;
use axum::{extract::State, http::StatusCode, Json};
use jmcp_app::AppState;
use jmcp_domain::ProcessObservation;
use serde_json::Value;

pub(crate) async fn zyal_status(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(state.zyal_status().map_err(internal_error)?))
}

pub(crate) async fn process_observations(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let observations = state.list_process_observations().map_err(internal_error)?;
    Ok(Json(serde_json::json!(observations)))
}

pub(crate) async fn record_process_observation(
    State(state): State<AppState>,
    Json(observation): Json<ProcessObservation>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let observation = state
        .record_process_observation(&observation)
        .map_err(internal_error)?;
    Ok(Json(serde_json::json!(observation)))
}
