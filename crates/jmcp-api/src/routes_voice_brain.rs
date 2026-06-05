//! Live voice-brain routes: persistent, toolset-aware, multi-turn sessions.
//!
//! These layer on JMCP's own primitives (`list_capabilities`, gated `call_tool`,
//! the store) — distinct from the stateless `/voice/turns` surface and from the
//! `/agent-sessions` replay channels. A turn runs the env-configured live jekko
//! reasoner; each completed turn is published to the agent-bus under the session
//! id so `/voice/brain/sessions/{id}/stream` forwards it live.

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use jmcp_agent_bus::{AgentBusEvent, AgentEventKind, EventBus};
use jmcp_app::AppState;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::routes::{bad_request, internal_error};
use crate::routes_agents::agent_bus;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BrainTurnRequest {
    pub(crate) transcript: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProposePersonaRequest {
    pub(crate) text: String,
    pub(crate) weight: f32,
}

/// `POST /voice/brain/sessions` — create a new multi-turn session.
pub(crate) async fn create_brain_session(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let session = state.create_brain_session().map_err(internal_error)?;
    Ok(Json(json!(session)))
}

/// `GET /voice/brain/sessions/{id}` — recall a session's turns and memory.
pub(crate) async fn get_brain_session(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let session = state
        .get_brain_session(id)
        .map_err(internal_error)?
        .ok_or((StatusCode::NOT_FOUND, format!("session not found: {id}")))?;
    Ok(Json(json!(session)))
}

/// `POST /voice/brain/sessions/{id}/turns` — run one live reasoning turn.
pub(crate) async fn run_brain_turn(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(request): Json<BrainTurnRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let turn = state
        .run_brain_turn_live(id, &request.transcript)
        .map_err(bad_request)?;
    // Publish the completed turn to the agent-bus under the session id so live
    // stream subscribers observe it; the audio id references the turn record.
    agent_bus().publish(AgentBusEvent::new(
        id.to_string(),
        turn.id.to_string(),
        AgentEventKind::Voice {
            audio_id: turn.id.to_string(),
        },
    ));
    Ok(Json(json!(turn)))
}

/// `GET /voice/brain/sessions/{id}/stream` — live websocket of turn events.
pub(crate) async fn brain_session_stream(Path(id): Path<String>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| forward_session(socket, id))
        .into_response()
}

/// `GET /voice/brain/persona` — list every persona capsule.
pub(crate) async fn list_personas(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(json!(state
        .list_personas()
        .map_err(internal_error)?)))
}

/// `POST /voice/brain/persona` — capture a proposed (inert) persona capsule.
pub(crate) async fn propose_persona(
    State(state): State<AppState>,
    Json(request): Json<ProposePersonaRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let capsule = state
        .propose_persona(request.text, request.weight)
        .map_err(bad_request)?;
    Ok(Json(json!(capsule)))
}

/// `POST /voice/brain/persona/{id}/promote` — promote (escalation-gated).
pub(crate) async fn promote_persona(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let capsule = state.promote_persona(id).map_err(bad_request)?;
    Ok(Json(json!(capsule)))
}

async fn forward_session(mut socket: WebSocket, session_id: String) {
    let bus = agent_bus();
    let mut live = bus.subscribe(&session_id);
    let backlog = bus.backlog(&session_id);
    let mut last_seq = 0;
    for event in backlog {
        last_seq = event.seq;
        if !send_event(&mut socket, &event).await {
            return;
        }
    }
    loop {
        match live.recv().await {
            Ok(event) => {
                if event.seq <= last_seq {
                    continue;
                }
                last_seq = event.seq;
                if !send_event(&mut socket, &event).await {
                    return;
                }
            }
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        }
    }
}

async fn send_event(socket: &mut WebSocket, event: &impl serde::Serialize) -> bool {
    let Ok(text) = serde_json::to_string(event) else {
        return true;
    };
    socket.send(Message::Text(text)).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmcp_store::SqliteStore;

    fn test_state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[tokio::test]
    async fn create_then_get_session_round_trips() {
        let state = test_state();
        let Json(created) = create_brain_session(State(state.clone())).await.unwrap();
        let id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
        let Json(fetched) = get_brain_session(State(state), Path(id)).await.unwrap();
        assert_eq!(fetched["id"], created["id"]);
        assert_eq!(fetched["turns"].as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn get_unknown_session_is_404() {
        let err = get_brain_session(State(test_state()), Path(Uuid::new_v4()))
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn persona_propose_then_promote_via_routes() {
        let state = test_state();
        let Json(proposed) = propose_persona(
            State(state.clone()),
            Json(ProposePersonaRequest {
                text: "be brief".to_owned(),
                weight: 0.2,
            }),
        )
        .await
        .unwrap();
        assert_eq!(proposed["promotionState"], "proposed");
        let id = Uuid::parse_str(proposed["id"].as_str().unwrap()).unwrap();
        let Json(promoted) = promote_persona(State(state.clone()), Path(id))
            .await
            .unwrap();
        assert_eq!(promoted["promotionState"], "promoted");
        let Json(list) = list_personas(State(state)).await.unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
    }
}
