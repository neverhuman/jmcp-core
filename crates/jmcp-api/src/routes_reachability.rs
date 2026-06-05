use crate::routes::{bad_request, internal_error};
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    Json,
};
use jmcp_app::AppState;
use jmcp_domain::ToolCallRequest;
use serde_json::{json, Value};

pub(crate) async fn healthz(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let systems = state.systems();
    let adapters = state.list_adapter_health().map_err(internal_error)?;
    Ok(Json(json!({
        "ok": true,
        "system": "JMCP",
        "protocol": jcp_core::JCP_VERSION,
        "systems": systems,
        "adapters": adapters,
        "streams": stream_status_payload(),
    })))
}

pub(crate) async fn metrics(
    State(state): State<AppState>,
) -> ([(header::HeaderName, &'static str); 1], String) {
    let work_orders = state
        .list_work_orders()
        .map(|items| items.len())
        .unwrap_or(0);
    let capabilities = state
        .list_capabilities()
        .map(|items| items.len())
        .unwrap_or(0);
    let body = format!(
        "jmcp_up 1\njmcp_work_orders {}\njmcp_capabilities {}\n",
        work_orders, capabilities
    );
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], body)
}

pub(crate) async fn toolplane_readiness(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let capabilities = state.list_capabilities().map_err(internal_error)?;
    let degraded = capabilities
        .iter()
        .filter(|card| {
            matches!(
                card.health,
                jmcp_domain::HealthLevel::Degraded | jmcp_domain::HealthLevel::Blocked
            )
        })
        .count();
    Ok(Json(json!({
        "ready": degraded == 0,
        "capabilityCount": capabilities.len(),
        "degradedCapabilityCount": degraded,
        "backends": backend_names(&capabilities),
        "sourceOfTruth": "sqlite-event-log",
    })))
}

pub(crate) async fn streams_status() -> Json<Value> {
    Json(stream_status_payload())
}

pub(crate) async fn streams_producers() -> Json<Value> {
    Json(json!({
        "sourceOfTruth": "sqlite-event-log",
        "producers": [
            {
                "id": "sqlite",
                "configured": true,
                "durable": true,
                "mode": "default-replay"
            },
            {
                "id": "iggy",
                "configured": std::env::var("JMCP_IGGY_ENDPOINT").is_ok(),
                "durable": true,
                "mode": "optional-mirror"
            },
            {
                "id": "fluvio",
                "configured": std::env::var("JMCP_FLUVIO_PROFILE").is_ok(),
                "durable": true,
                "mode": "optional-mirror"
            },
            {
                "id": "kafka",
                "configured": std::env::var("JMCP_KAFKA_BROKERS").is_ok(),
                "durable": true,
                "mode": "optional-redacted-mirror"
            }
        ]
    }))
}

pub(crate) async fn mcp_backend_tools(
    State(state): State<AppState>,
    Path(backend): Path<String>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let tools = state
        .list_capabilities()
        .map_err(internal_error)?
        .into_iter()
        .filter(|card| card.provider == backend || card.owner == backend)
        .collect::<Vec<_>>();
    Ok(Json(json!(tools)))
}

pub(crate) async fn mcp_backend_tool_call(
    State(state): State<AppState>,
    Path((backend, tool)): Path<(String, String)>,
    Json(request): Json<ToolCallRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let capability = match state
        .list_capabilities()
        .map_err(internal_error)?
        .into_iter()
        .find(|card| card.id == tool)
    {
        Some(capability) => capability,
        None => return Err(bad_request(format!("unknown capability: {tool}"))),
    };
    if capability.provider != backend && capability.owner != backend {
        return Err(bad_request(format!(
            "capability {tool} is not owned by backend {backend}"
        )));
    }
    let observation = tokio::task::spawn_blocking(move || state.call_tool(&tool, request))
        .await
        .map_err(internal_error)?
        .map_err(bad_request)?;
    Ok(Json(json!(observation)))
}

fn stream_status_payload() -> Value {
    json!({
        "sourceOfTruth": "sqlite-event-log",
        "topics": [
            "jmcp.events",
            "jmcp.agent.sessions",
            "jmcp.tool.calls",
            "jmcp.voice.turns",
            "jmcp.memory.events",
            "jmcp.finetune.candidates",
            "jmcp.metrics"
        ],
        "surfaces": [
            "/events",
            "/agent-sessions/{id}/stream",
            "/streams/status",
            "/streams/producers"
        ],
        "redaction": "enabled-before-external-mirror",
    })
}

fn backend_names(cards: &[jmcp_domain::CapabilityCard]) -> Vec<String> {
    let mut names = cards
        .iter()
        .map(|card| card.provider.clone())
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::{Path, State};
    use jmcp_domain::ToolCallRequest;
    use jmcp_store::SqliteStore;
    use serde_json::json;

    fn test_state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[tokio::test]
    async fn reachability_routes_report_health_streams_and_backend_tools() {
        let state = test_state();
        let Json(health) = healthz(State(state.clone())).await.unwrap();
        assert_eq!(health["ok"], true);
        assert_eq!(health["streams"]["sourceOfTruth"], "sqlite-event-log");

        let Json(status) = streams_status().await;
        assert!(status["topics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|topic| topic == "jmcp.voice.turns"));

        let Json(tools) = mcp_backend_tools(State(state), Path("veox".to_owned()))
            .await
            .unwrap();
        assert!(tools
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["id"] == "veox.status"));
    }

    #[tokio::test]
    async fn mcp_backend_call_routes_through_tool_policy() {
        let Json(observation) = mcp_backend_tool_call(
            State(test_state()),
            Path(("veox".to_owned(), "veox.status".to_owned())),
            Json(ToolCallRequest {
                input: json!({}),
                reason: Some("unit".to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(observation["status"], "completed");
    }
}
