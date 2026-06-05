//! Live agent-monitoring routes: list tapped agents and stream one over a
//! websocket.
//!
//! Events flow onto a process-wide [`InMemoryBus`] (the [`agent_bus`] hub);
//! producers — the subprocess tap, broker tool-call observers — publish, and the
//! `/agents/{id}/stream` websocket replays the retained backlog then forwards
//! live events. The bus is the transport seam a Kafka-compatible streaming
//! backend (declared in `agent/boundaries.toml`) slots into without touching
//! these handlers.

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path,
    },
    response::{IntoResponse, Response},
    Json,
};
use jmcp_agent_bus::{EventBus, InMemoryBus};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use tokio::sync::broadcast::error::RecvError;

static AGENT_BUS: OnceLock<Arc<InMemoryBus>> = OnceLock::new();

/// The process-wide agent-monitoring bus.
pub(crate) fn agent_bus() -> &'static Arc<InMemoryBus> {
    AGENT_BUS.get_or_init(|| Arc::new(InMemoryBus::new()))
}

/// `GET /agents` — summaries for every agent the bus has observed.
pub(crate) async fn list_agents() -> Json<Value> {
    let agents = agent_bus()
        .agents()
        .into_iter()
        .map(|summary| {
            json!({
                "agentId": summary.agent_id,
                "lastSeq": summary.last_seq,
                "backlogLen": summary.backlog_len,
            })
        })
        .collect::<Vec<_>>();
    Json(Value::Array(agents))
}

/// `GET /agents/{id}/stream` — websocket upgrade replaying then forwarding events.
pub(crate) async fn agent_stream(Path(id): Path<String>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| forward_agent(socket, id))
        .into_response()
}

async fn forward_agent(mut socket: WebSocket, agent_id: String) {
    let bus = agent_bus();
    // Subscribe before draining the backlog so no event published in between is
    // lost; the live loop then skips anything already replayed.
    let mut live = bus.subscribe(&agent_id);
    let backlog = bus.backlog(&agent_id);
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
            // A lagged subscriber missed events; keep forwarding from the next.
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
    use jmcp_agent_bus::{AgentBusEvent, AgentEventKind, TtyStream};

    #[tokio::test]
    async fn list_agents_reports_published_agents() {
        let bus = agent_bus();
        bus.publish(AgentBusEvent::new(
            "route-test-agent",
            "run-1",
            AgentEventKind::TtyChunk {
                stream: TtyStream::Stdout,
                text: "hi".to_owned(),
            },
        ));
        let Json(value) = list_agents().await;
        let found = value
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["agentId"] == "route-test-agent" && entry["lastSeq"] == 1);
        assert!(found, "published agent must appear in the listing");
    }
}
