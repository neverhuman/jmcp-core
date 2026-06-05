use crate::routes::internal_error;
use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, Sse},
    response::{IntoResponse, Response},
    Json,
};
use jmcp_app::AppState;
use jmcp_domain::{AgentSession, AgentSessionFrame, ProcessObservation};
use serde_json::{json, Value};
use std::convert::Infallible;
use uuid::Uuid;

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

pub(crate) async fn agent_sessions(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let sessions = state.list_agent_sessions().map_err(internal_error)?;
    Ok(Json(json!(sessions)))
}

pub(crate) async fn record_agent_session(
    State(state): State<AppState>,
    Json(session): Json<AgentSession>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let session = state
        .record_agent_session(&session)
        .map_err(internal_error)?;
    Ok(Json(json!(session)))
}

pub(crate) async fn record_agent_session_frame(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(mut frame): Json<AgentSessionFrame>,
) -> Result<Json<Value>, (StatusCode, String)> {
    frame.session_id = id;
    let frame = state
        .record_agent_session_frame(&frame)
        .map_err(internal_error)?;
    Ok(Json(json!(frame)))
}

pub(crate) async fn stream_agent_session(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let events = state.agent_session_stream_events(id).unwrap_or_else(|err| {
        vec![(
            "jmcp.agent.session.error".to_owned(),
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

pub(crate) async fn ws_agent_session(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    ws: WebSocketUpgrade,
) -> Response {
    let events = state.agent_session_stream_events(id).unwrap_or_else(|err| {
        vec![(
            "jmcp.agent.session.error".to_owned(),
            json!({ "error": err.to_string() }),
        )]
    });
    ws.on_upgrade(move |socket| send_agent_session_backlog(socket, events))
        .into_response()
}

async fn send_agent_session_backlog(mut socket: WebSocket, events: Vec<(String, Value)>) {
    for (event, data) in events {
        let payload = json!({ "event": event, "data": data });
        let Ok(text) = serde_json::to_string(&payload) else {
            continue;
        };
        if socket.send(Message::Text(text)).await.is_err() {
            return;
        }
    }
}
