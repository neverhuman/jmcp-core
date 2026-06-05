#[path = "routes_toolplane_ask.rs"]
mod ask;
#[path = "routes_toolplane_capabilities.rs"]
mod capabilities;
#[path = "routes_toolplane_memory.rs"]
mod memory;
#[path = "routes_toolplane_process.rs"]
mod process;

pub(crate) use ask::*;
pub(crate) use capabilities::*;
pub(crate) use memory::*;
pub(crate) use process::*;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::{Path, State},
        http::{header, StatusCode},
        response::IntoResponse,
        Json,
    };
    use chrono::Utc;
    use jmcp_app::AppState;
    use jmcp_domain::{
        AgentSession, AgentSessionFrame, AgentSessionStatus, AskRequest, Evidence,
        MemoryPromotionState, MemoryProposal, MemoryProposalStatus, MemoryQuarantineRequest,
        MemoryQuery, PlanRequest, ToolCallRequest,
    };
    use jmcp_store::SqliteStore;
    use serde_json::json;
    use uuid::Uuid;

    fn test_state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[tokio::test]
    async fn capabilities_route_includes_core_broker_cards() {
        let Json(value) = capabilities(
            axum::extract::State(test_state()),
            axum::extract::Query(Default::default()),
        )
        .await
        .unwrap();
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
            axum::extract::State(state.clone()),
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
        assert!(value["confidence"].as_str().unwrap().contains("evidence"));
        let calls = state.tool_calls().unwrap();
        assert!(calls["plans"].as_array().unwrap().len() >= 2);
        assert!(calls["observations"].as_array().unwrap().len() >= 2);
    }

    #[tokio::test]
    async fn high_risk_tool_call_is_denied_and_escalated() {
        let state = test_state();
        let Json(value) = call_tool(
            axum::extract::State(state.clone()),
            Path("zyal.run".to_owned()),
            Json(ToolCallRequest {
                input: json!({ "manifest": {} }),
                reason: Some("test".to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            }),
        )
        .await
        .unwrap();

        assert_eq!(value["status"], "denied");
        let calls = state.tool_calls().unwrap();
        assert_eq!(calls["escalations"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn call_tool_route_rejects_unknown_capability() {
        let error = call_tool(
            State(test_state()),
            Path("does.not.exist".to_owned()),
            Json(ToolCallRequest {
                input: json!({}),
                reason: None,
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            }),
        )
        .await
        .unwrap_err();

        assert_eq!(error.0, StatusCode::BAD_REQUEST);
        assert!(error.1.contains("unknown capability"));
    }

    #[tokio::test]
    async fn dry_run_tool_route_reports_dry_run_ready_observation() {
        let Json(value) = dry_run_tool(
            State(test_state()),
            Path("veox.status".to_owned()),
            Json(ToolCallRequest {
                input: json!({}),
                reason: None,
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            }),
        )
        .await
        .unwrap();

        assert_eq!(value["status"], "dry_run_ready");
    }

    #[tokio::test]
    async fn call_tool_route_reports_completed_observation() {
        let Json(value) = call_tool(
            State(test_state()),
            Path("veox.status".to_owned()),
            Json(ToolCallRequest {
                input: json!({}),
                reason: None,
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            }),
        )
        .await
        .unwrap();

        assert_eq!(value["status"], "completed");
    }

    #[tokio::test]
    async fn execute_plan_route_rejects_unknown_plan() {
        let error = execute_plan(State(test_state()), Path(Uuid::new_v4()))
            .await
            .unwrap_err();

        assert_eq!(error.0, StatusCode::BAD_REQUEST);
        assert!(error.1.contains("plan not found"));
    }

    #[tokio::test]
    async fn plan_stream_route_returns_sse_response() {
        let state = test_state();
        let Json(value) = create_plan(
            axum::extract::State(state.clone()),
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

        let response = stream_plan(axum::extract::State(state), Path(id))
            .await
            .into_response();

        assert_eq!(response.status(), axum::http::StatusCode::OK);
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

        let _ = propose_memory(axum::extract::State(state.clone()), Json(proposal))
            .await
            .unwrap();
        let Json(search) = search_memory(
            axum::extract::State(state.clone()),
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

        let Json(promoted) = promote_memory_proposal(axum::extract::State(state.clone()), Path(id))
            .await
            .unwrap();
        assert_eq!(promoted["state"], "promoted");

        let Json(pack) = memory_context_pack(
            axum::extract::State(state.clone()),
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

        let Json(report) = run_memory_maintenance(axum::extract::State(state))
            .await
            .unwrap();
        assert!(report["expired"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn memory_quarantine_route_records_diagnostics() {
        let state = test_state();
        let proposal = memory_proposal("Quarantine route memory");
        let id = proposal.id;
        let _ = propose_memory(axum::extract::State(state.clone()), Json(proposal))
            .await
            .unwrap();

        let Json(quarantine) = quarantine_memory_proposal(
            axum::extract::State(state),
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

    #[tokio::test]
    async fn agent_session_routes_record_and_stream_frames() {
        let state = test_state();
        let now = Utc::now();
        let session = AgentSession {
            id: Uuid::new_v4(),
            session_key: "codex:local:1".to_owned(),
            provider: "codex".to_owned(),
            subject: Some("repo:jmcp".to_owned()),
            status: AgentSessionStatus::Running,
            process_key: Some("pty:codex:1".to_owned()),
            stream_uri: Some("pty://codex/1".to_owned()),
            metadata: json!({ "source": "test" }),
            started_at: now,
            updated_at: now,
        };
        let Json(stored) = record_agent_session(State(state.clone()), Json(session.clone()))
            .await
            .unwrap();
        assert_eq!(stored["id"], session.id.to_string());

        let frame = AgentSessionFrame {
            id: Uuid::new_v4(),
            session_id: Uuid::new_v4(),
            seq: 1,
            stream: "stdout".to_owned(),
            text: "working".to_owned(),
            redacted: false,
            metadata: json!({}),
            observed_at: now,
        };
        let Json(stored_frame) =
            record_agent_session_frame(State(state.clone()), Path(session.id), Json(frame))
                .await
                .unwrap();
        assert_eq!(stored_frame["sessionId"], session.id.to_string());

        let response = stream_agent_session(State(state), Path(session.id))
            .await
            .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains("text/event-stream"));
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
