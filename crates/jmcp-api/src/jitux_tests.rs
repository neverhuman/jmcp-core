use crate::jitux::{
    create_jitux_session, hub, jitux_session_action, jitux_session_stream,
    live_projection_from_sources, task_draft_projection, CreateJituxSessionRequest,
    JituxActionRequest, PromptIntent,
};
use crate::routes_fleet_board::{
    FleetBoardArtifactState, FleetBoardPayload, FleetBoardRepo, FleetBoardTotals,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use jmcp_adapter_jeryu::{EcosystemSnapshot, EcosystemTool};
use jmcp_app::AppState;
use jmcp_domain::{
    AgentSession, AgentSessionStatus, JituxFrame, MicrotaskOverrides, PaneKind, ProcessObservation,
    ProcessStatus,
};
use jmcp_store::SqliteStore;
use serde_json::json;
use uuid::Uuid;

fn test_state_with_blocker() -> AppState {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    state
        .submit_microtask("research.concept-scan", MicrotaskOverrides::default())
        .expect("microtask work order");
    state
}

fn fleet_repo(name: &str) -> FleetBoardRepo {
    FleetBoardRepo {
        name: name.to_owned(),
        path: format!("/home/ubuntu/{name}"),
        branch: Some("main".to_owned()),
        host: Some("jeryu".to_owned()),
        dirty: Some(0),
        dirty_files: Some(0),
        last_commit_sha: Some("abc123".to_owned()),
        head_sha: Some("abc123".to_owned()),
        last_commit_when: Some("2026-06-05T00:00:00Z".to_owned()),
        last_commit_epoch: Some(1_780_000_000),
        last_binary_epoch: None,
        last_tests_epoch: None,
        version: Some("abc123".to_owned()),
        ci_configured: true,
        score: Some(52),
        raw: Some(70),
        caps: vec!["release-readiness-gap".to_owned()],
        caps_count: Some(1),
        hard_findings: Some(3),
        hl_level: Some("HL2".to_owned()),
        score_source: Some("fresh".to_owned()),
        score_freshness: "fresh".to_owned(),
        active_runner_count: 4,
        runner_busy: false,
        runner_hint: Some("4 local runners, 0 recently busy".to_owned()),
        main_ci_age_seconds: None,
        jeryu_gate: "missing-receipts".to_owned(),
        artifact_state: FleetBoardArtifactState {
            local: "missing".to_owned(),
            dev_canary: "missing".to_owned(),
            prod: "missing".to_owned(),
            release: "missing".to_owned(),
            promote: "missing".to_owned(),
            latest_sha: Some("abc123".to_owned()),
        },
        top_findings: vec!["".to_owned()],
        top_tool_opportunities: vec!["audit-ci".to_owned()],
    }
}

fn fleet_board(repo: FleetBoardRepo) -> FleetBoardPayload {
    FleetBoardPayload {
        generated_at_note: "test fleet board".to_owned(),
        schema: "fleet-board.schema.md".to_owned(),
        repos: vec![repo],
        totals: FleetBoardTotals {
            repo_count: 1,
            audited: 1,
            failed: 0,
            min_score: Some(52),
            max_score: Some(52),
            average_score: Some(52.0),
            total_hard_findings: 3,
            below_threshold: 1,
        },
        errors: Vec::new(),
    }
}

fn live_ecosystem() -> EcosystemSnapshot {
    EcosystemSnapshot {
        tools: vec![EcosystemTool {
            name: "jeryu.get_system_snapshot".to_owned(),
            class_name: "GetSystemSnapshot".to_owned(),
            conformance: "read-only".to_owned(),
            side_effects: "read-only".to_owned(),
            data_classes: Vec::new(),
            repo: Some("jeryu".to_owned()),
            provider: Some("jeryu".to_owned()),
            health: Some("warning".to_owned()),
            depends_on: Vec::new(),
            queue: Some(0),
        }],
        repos: Vec::new(),
        live: true,
        degraded_reason: String::new(),
    }
}

fn running_jeryu_session() -> AgentSession {
    AgentSession {
        id: Uuid::new_v4(),
        session_key: "jeryu.worker".to_owned(),
        provider: "jeryu".to_owned(),
        subject: Some("jeryu repo proof".to_owned()),
        status: AgentSessionStatus::Running,
        process_key: Some("proc-jeryu".to_owned()),
        stream_uri: Some("/agent-sessions/test/stream".to_owned()),
        metadata: json!({}),
        started_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

fn running_jeryu_process() -> ProcessObservation {
    ProcessObservation {
        id: Uuid::new_v4(),
        process_key: "proc-jeryu".to_owned(),
        command: Some("jeryu proof jankurai".to_owned()),
        status: ProcessStatus::Running,
        pty: Some("pty".to_owned()),
        stuck: false,
        diagnostic_class: None,
        started_at: Some(Utc::now()),
        updated_at: Utc::now(),
    }
}

#[tokio::test]
async fn creating_session_returns_stream_and_ws_paths() {
    let response = create_jitux_session(
        State(test_state_with_blocker()),
        Json(CreateJituxSessionRequest {
            prompt: Some("What's blocking the queue right now?".to_owned()),
            source: Some("text".to_owned()),
        }),
    )
    .await
    .unwrap()
    .0;

    assert!(response.session_id.starts_with("jitux_"));
    assert!(response.stream_url.ends_with("/stream"));
    assert!(response.ws_url.ends_with("/ws"));
    let frames = hub()
        .backlog(&response.session_id)
        .expect("session backlog");
    assert!(matches!(frames.first(), Some(JituxFrame::DeckPatch { .. })));
    assert!(frames
        .iter()
        .any(|frame| matches!(frame, JituxFrame::CardGhost { .. })));
    assert!(frames
        .iter()
        .any(|frame| matches!(frame, JituxFrame::FocusChange { .. })));
    assert!(frames
        .iter()
        .any(|frame| matches!(frame, JituxFrame::ActionReady { .. })));
    assert!(frames
        .iter()
        .any(|frame| matches!(frame, JituxFrame::CardHydrated { .. })));
    assert!(frames.iter().any(|frame| match frame {
        JituxFrame::DeckRankChanged {
            ordered_pane_ids, ..
        } => ordered_pane_ids
            .iter()
            .any(|pane_id| pane_id.starts_with("queue_blockers:")),
        _ => false,
    }));
}

#[test]
fn jeryu_projection_includes_repo_score_worker_issue_and_opportunity_panes() {
    let projection = live_projection_from_sources(
        PromptIntent::Jeryu,
        fleet_board(fleet_repo("jeryu")),
        live_ecosystem(),
        vec![running_jeryu_session()],
        vec![running_jeryu_process()],
        Vec::new(),
    );
    let titles = projection
        .panes
        .iter()
        .map(|pane| pane.title.as_str())
        .collect::<Vec<_>>();

    assert!(titles.contains(&"Jeryu overview"));
    assert!(titles.contains(&"jeryu repo"));
    assert!(titles.contains(&"jeryu repo proof"));
    assert!(titles.contains(&"proc-jeryu"));
    assert!(titles.contains(&"jeryu priority issue"));
    assert!(titles.contains(&"jeryu runner opportunity"));
    assert!(projection.panes.iter().any(|pane| {
        pane.title == "jeryu priority issue"
            && pane
                .preview
                .headline
                .contains("Jankurai cap: release-readiness-gap")
    }));
}

#[test]
fn graph_projection_uses_cached_fleet_and_ecosystem_sources() {
    let projection = live_projection_from_sources(
        PromptIntent::CodeGraph,
        fleet_board(fleet_repo("jmcp")),
        live_ecosystem(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );

    assert!(projection
        .panes
        .iter()
        .any(|pane| pane.title == "Fleet score figure"));
    assert!(projection
        .panes
        .iter()
        .any(|pane| pane.title == "jmcp graph cache"));
    assert!(projection
        .panes
        .iter()
        .any(|pane| pane.title == "Ecosystem tool graph"));
}

#[test]
fn task_prompts_create_draft_projection_with_approval_action() {
    let projection = task_draft_projection(Some("start a new task on jmcp"));

    assert_eq!(projection.panes.len(), 1);
    assert_eq!(projection.panes[0].kind, PaneKind::Autonomy);
    assert!(projection
        .prepared_actions
        .get("task:intake")
        .and_then(|actions| actions.first())
        .is_some_and(|action| action.requires_approval && !action.ready));
}

#[tokio::test]
async fn action_route_is_preview_only() {
    let response = create_jitux_session(
        State(test_state_with_blocker()),
        Json(CreateJituxSessionRequest {
            prompt: None,
            source: None,
        }),
    )
    .await
    .unwrap()
    .0;
    let Json(preview) = jitux_session_action(
        Path(response.session_id),
        Json(JituxActionRequest {
            action_id: "show_evidence".to_owned(),
        }),
    )
    .await
    .unwrap();

    assert_eq!(preview["mode"], "preview_only");
    assert_eq!(preview["committed"], false);
}

#[tokio::test]
async fn unknown_session_stream_is_not_found() {
    let error = jitux_session_stream(Path("missing".to_owned()))
        .await
        .unwrap_err();

    assert_eq!(error, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn unknown_session_action_is_not_found() {
    let error = jitux_session_action(
        Path("missing".to_owned()),
        Json(JituxActionRequest {
            action_id: "show_evidence".to_owned(),
        }),
    )
    .await
    .unwrap_err();

    assert_eq!(error, StatusCode::NOT_FOUND);
}
