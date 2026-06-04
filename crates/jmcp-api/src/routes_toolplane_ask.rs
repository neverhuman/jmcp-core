use crate::routes::{bad_request, internal_error};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, Sse},
    Json,
};
use jmcp_app::AppState;
use jmcp_domain::{AskKind, AskRequest, PlanRequest};
use serde_json::{json, Value};
use std::convert::Infallible;
use uuid::Uuid;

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
    let plan = tokio::task::spawn_blocking(move || state.execute_plan(id))
        .await
        .map_err(internal_error)?
        .map_err(bad_request)?;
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
