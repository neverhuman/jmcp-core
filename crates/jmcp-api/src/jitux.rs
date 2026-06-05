use crate::routes::internal_error;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::StatusCode,
    response::{
        sse::{Event, Sse},
        IntoResponse, Response,
    },
    Json,
};
use chrono::Utc;
use jmcp_adapter_jeryu::{EcosystemSnapshot, HttpJeryuClient, JeryuEcosystem};
use jmcp_app::AppState;
use jmcp_domain::{
    ActionSafetyClass, AgentSession, CardLod, DeckMode, DeckPatch, DeckRankFactors, DeckRankReason,
    JituxEvidenceRef, JituxFrame, JituxFrameBase, JituxFrameSource, PaneKind, PaneRankReason,
    PaneRisk, PaneStatus, PaneVm, PreparedAction, PreparedTab, ProcessObservation, WorkOrder,
    WorkOrderStatus,
};
use jmcp_now::{queue_blockers_projection, NowReads, QueueBlockersProjection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    convert::Infallible,
    sync::{Arc, Mutex, OnceLock},
};
use tokio_stream::{self as stream, Stream};
use uuid::Uuid;

use crate::jitux_live_cards::{
    agent_session_candidate, degraded_candidate, ecosystem_graph_candidate, evidence_ref,
    fleet_graph_candidate, has_jeryu_text, is_active_process, is_active_session,
    jeryu_overview_candidate, number_counter, pane_vm, process_candidate, rank_reason,
    repo_candidate, repo_graph_candidate, repo_issue_candidate, repo_opportunity_candidate,
    text_counter, work_order_candidate, PaneCandidate,
};
use crate::routes_fleet_board::{read_fleet_board, FleetBoardPayload};

const MAX_SESSIONS: usize = 64;
const MAX_BACKLOG: usize = 64;

static JITUX_HUB: OnceLock<Arc<JituxHub>> = OnceLock::new();

pub(crate) fn hub() -> &'static Arc<JituxHub> {
    JITUX_HUB.get_or_init(|| Arc::new(JituxHub::default()))
}

#[derive(Default)]
pub(crate) struct JituxHub {
    sessions: Mutex<HashMap<String, JituxSession>>,
}

#[derive(Clone)]
struct JituxSession {
    backlog: Vec<JituxFrame>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateJituxSessionRequest {
    pub(crate) prompt: Option<String>,
    pub(crate) source: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateJituxSessionResponse {
    pub(crate) session_id: String,
    pub(crate) stream_url: String,
    pub(crate) ws_url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JituxActionRequest {
    pub(crate) action_id: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PromptIntent {
    QueueBlockers,
    Jeryu,
    SystemReport,
    CodeGraph,
    TaskDraft,
}

#[derive(Clone)]
pub(crate) struct JituxProjection {
    pub(crate) deck_title: String,
    pub(crate) panes: Vec<PaneVm>,
    pub(crate) rank_reasons: Vec<PaneRankReason>,
    pub(crate) prepared_actions: HashMap<String, Vec<PreparedAction>>,
    pub(crate) evidence_refs: HashMap<String, Vec<JituxEvidenceRef>>,
    pub(crate) summary: String,
}

impl JituxProjection {
    fn from_queue(prompt: Option<&str>, projection: QueueBlockersProjection) -> Self {
        let title = match prompt {
            Some(prompt) if prompt.to_lowercase().contains("queue") => "Scanning queue blockers",
            _ => "Preparing Mission Deck",
        };
        Self {
            deck_title: title.to_owned(),
            panes: projection.panes,
            rank_reasons: projection.rank_reasons,
            prepared_actions: projection.prepared_actions,
            evidence_refs: projection.evidence_refs,
            summary: "Queue blocker deck prepared.".to_owned(),
        }
    }
}

impl JituxHub {
    fn create_session(
        &self,
        request: &CreateJituxSessionRequest,
        projection: JituxProjection,
    ) -> CreateJituxSessionResponse {
        let session_id = format!("jitux_{}", Uuid::new_v4().simple());
        let frames = ignition_frames(&session_id, request.source.as_deref(), projection);
        let mut sessions = self.sessions.lock().expect("jitux hub mutex poisoned");
        if sessions.len() >= MAX_SESSIONS {
            if let Some(oldest) = sessions.keys().next().cloned() {
                sessions.remove(&oldest);
            }
        }
        sessions.insert(session_id.clone(), JituxSession { backlog: frames });
        CreateJituxSessionResponse {
            stream_url: format!("/jitux/sessions/{session_id}/stream"),
            ws_url: format!("/jitux/sessions/{session_id}/ws"),
            session_id,
        }
    }

    pub(crate) fn backlog(&self, session_id: &str) -> Option<Vec<JituxFrame>> {
        self.sessions
            .lock()
            .expect("jitux hub mutex poisoned")
            .get(session_id)
            .map(|session| session.backlog.clone())
    }

    fn action_preview(&self, session_id: &str, action_id: &str) -> Option<Value> {
        self.backlog(session_id)?;
        Some(json!({
            "sessionId": session_id,
            "actionId": action_id,
            "mode": "preview_only",
            "committed": false,
            "message": "JITUX actions are previews unless committed through JMCP authority routes."
        }))
    }
}

pub(crate) async fn create_jitux_session(
    State(state): State<AppState>,
    Json(request): Json<CreateJituxSessionRequest>,
) -> Result<Json<CreateJituxSessionResponse>, (StatusCode, String)> {
    let intent = prompt_intent(request.prompt.as_deref());
    let projection = match intent {
        PromptIntent::QueueBlockers => {
            let reads = NowReads::from_state(&state).map_err(internal_error)?;
            JituxProjection::from_queue(
                request.prompt.as_deref(),
                queue_blockers_projection(&reads, Utc::now()),
            )
        }
        PromptIntent::TaskDraft => task_draft_projection(request.prompt.as_deref()),
        PromptIntent::Jeryu | PromptIntent::SystemReport | PromptIntent::CodeGraph => {
            live_projection(&state, intent)
                .await
                .map_err(internal_error)?
        }
    };
    Ok(Json(hub().create_session(&request, projection)))
}

pub(crate) async fn jitux_session_stream(
    Path(id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    let frames = hub().backlog(&id).ok_or(StatusCode::NOT_FOUND)?;
    let stream = stream::iter(frames.into_iter().map(|frame| {
        let data = serde_json::to_string(&frame).unwrap_or_else(|_| "{}".to_owned());
        Ok(Event::default().event("jitux.frame").data(data))
    }));
    Ok(Sse::new(stream))
}

pub(crate) async fn jitux_session_ws(Path(id): Path<String>, ws: WebSocketUpgrade) -> Response {
    let Some(frames) = hub().backlog(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    ws.on_upgrade(move |socket| send_backlog(socket, frames))
        .into_response()
}

pub(crate) async fn jitux_session_action(
    Path(id): Path<String>,
    Json(request): Json<JituxActionRequest>,
) -> Result<Json<Value>, StatusCode> {
    let preview = hub()
        .action_preview(&id, &request.action_id)
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(preview))
}

async fn send_backlog(mut socket: WebSocket, frames: Vec<JituxFrame>) {
    for frame in frames {
        let Ok(data) = serde_json::to_string(&frame) else {
            continue;
        };
        if socket.send(Message::Text(data)).await.is_err() {
            return;
        }
    }
}

async fn live_projection(
    state: &AppState,
    intent: PromptIntent,
) -> anyhow::Result<JituxProjection> {
    let board = read_fleet_board();
    let ecosystem = match HttpJeryuClient::from_env().ecosystem().await {
        Ok(snapshot) => snapshot,
        Err(err) => EcosystemSnapshot::degraded(format!("jeryu ecosystem error: {err}")),
    };
    Ok(live_projection_from_sources(
        intent,
        board,
        ecosystem,
        state.list_agent_sessions()?,
        state.list_process_observations()?,
        state.list_work_orders()?,
    ))
}

pub(crate) fn live_projection_from_sources(
    intent: PromptIntent,
    board: FleetBoardPayload,
    ecosystem: EcosystemSnapshot,
    agent_sessions: Vec<AgentSession>,
    process_observations: Vec<ProcessObservation>,
    work_orders: Vec<WorkOrder>,
) -> JituxProjection {
    let title = match intent {
        PromptIntent::Jeryu => "Jeryu Active Card Deck",
        PromptIntent::CodeGraph => "Code Graph Card Deck",
        PromptIntent::SystemReport => "System Status Card Deck",
        PromptIntent::QueueBlockers | PromptIntent::TaskDraft => "Mission Deck",
    };
    let mut candidates = Vec::new();
    let fleet_live = !board.repos.is_empty();

    if intent == PromptIntent::Jeryu && (fleet_live || ecosystem.live) {
        candidates.push(jeryu_overview_candidate(
            &board,
            &ecosystem,
            &agent_sessions,
            &process_observations,
        ));
    }

    if fleet_live {
        if matches!(intent, PromptIntent::SystemReport | PromptIntent::CodeGraph) {
            candidates.push(fleet_graph_candidate(&board));
        }
        for repo in &board.repos {
            if intent == PromptIntent::Jeryu {
                candidates.push(repo_candidate(repo));
            }
            if let Some(issue) = repo_issue_candidate(repo) {
                candidates.push(issue);
            }
            if let Some(opportunity) = repo_opportunity_candidate(repo) {
                candidates.push(opportunity);
            }
            if intent == PromptIntent::CodeGraph {
                candidates.push(repo_graph_candidate(repo));
            }
        }
    } else {
        candidates.push(degraded_candidate(
            "fleet-board",
            &board.generated_at_note,
            760,
        ));
    }

    if ecosystem.live {
        if intent == PromptIntent::CodeGraph {
            candidates.push(ecosystem_graph_candidate(&ecosystem));
        }
    } else {
        candidates.push(degraded_candidate(
            "Jeryu ecosystem",
            ecosystem.degraded_reason.as_str(),
            if intent == PromptIntent::Jeryu {
                880
            } else {
                700
            },
        ));
    }

    candidates.extend(
        agent_sessions
            .iter()
            .filter(|session| is_active_session(session))
            .filter(|session| {
                intent != PromptIntent::Jeryu
                    || has_jeryu_text(&format!(
                        "{} {} {}",
                        session.provider,
                        session.session_key,
                        session.subject.clone().unwrap_or_default()
                    ))
            })
            .map(agent_session_candidate),
    );
    candidates.extend(
        process_observations
            .iter()
            .filter(|process| is_active_process(process))
            .filter(|process| {
                intent != PromptIntent::Jeryu
                    || has_jeryu_text(&format!(
                        "{} {}",
                        process.process_key,
                        process.command.clone().unwrap_or_default()
                    ))
            })
            .map(process_candidate),
    );

    if intent == PromptIntent::SystemReport {
        candidates.extend(
            work_orders
                .iter()
                .filter(|order| {
                    !matches!(
                        order.status,
                        WorkOrderStatus::Completed | WorkOrderStatus::Cancelled
                    )
                })
                .map(work_order_candidate),
        );
    }

    build_projection(
        title,
        candidates,
        "Prompt-aware Mission Deck ignition frames emitted.",
    )
}

pub(crate) fn task_draft_projection(prompt: Option<&str>) -> JituxProjection {
    let prompt = prompt.unwrap_or("new task").trim();
    let candidate = PaneCandidate {
        pane: pane_vm(
            "task:intake",
            PaneKind::Autonomy,
            "Task intake draft",
            PaneRisk::Medium,
            "Clarify repository, desired outcome, mutation boundary, and proof lane before any work starts.",
            vec![
                "draft".to_owned(),
                "clarifying_questions".to_owned(),
                "approval_first".to_owned(),
            ],
            vec![
                text_counter("prompt", if prompt.is_empty() { "missing" } else { "captured" }),
                number_counter("questions", 4),
            ],
            vec![PreparedTab::Evidence, PreparedTab::Actions, PreparedTab::Raw],
        ),
        priority: 900,
        reason: "Task-starting prompts create draft cards first; no mutating work starts before clarification and approval.".to_owned(),
        evidence: vec![
            evidence_ref("task-question-repo", "Which repo or codebase owns this task?", "jmcp://task-draft/question/repo"),
            evidence_ref("task-question-done", "What result should count as done?", "jmcp://task-draft/question/done"),
            evidence_ref("task-question-proof", "Which proof lane should apply?", "jmcp://task-draft/question/proof"),
            evidence_ref("task-question-approval", "Should this stay read-only until explicit approval?", "jmcp://task-draft/question/approval"),
        ],
        actions: vec![PreparedAction {
            id: "draft.task-intake".to_owned(),
            label: "Prepare task draft".to_owned(),
            command: "jmcp.task-draft.prepare".to_owned(),
            safety: ActionSafetyClass::ApprovalRequired,
            ready: false,
            requires_approval: true,
            reason: "Task intake is a draft until the operator confirms scope and authority.".to_owned(),
            preview_ref: Some("jmcp://task-draft".to_owned()),
        }],
    };
    build_projection(
        "Task Intake Card Deck",
        vec![candidate],
        "Task intake draft prepared without mutation.",
    )
}

fn build_projection(
    deck_title: &str,
    mut candidates: Vec<PaneCandidate>,
    summary: &str,
) -> JituxProjection {
    candidates.sort_by(|left, right| {
        right
            .priority
            .cmp(&left.priority)
            .then_with(|| left.pane.id.cmp(&right.pane.id))
    });
    candidates.truncate(24);

    let mut panes = Vec::with_capacity(candidates.len());
    let mut rank_reasons = Vec::with_capacity(candidates.len());
    let mut prepared_actions = HashMap::new();
    let mut evidence_refs = HashMap::new();
    for (index, mut candidate) in candidates.into_iter().enumerate() {
        candidate.pane.rank = (index + 1) as f32;
        if index == 0 {
            candidate.pane.status = PaneStatus::Active;
            candidate.pane.lod = CardLod::Focus;
        }
        rank_reasons.push(PaneRankReason {
            pane_id: candidate.pane.id.clone(),
            reason: rank_reason(candidate.priority, &candidate.reason, candidate.pane.risk),
        });
        if !candidate.evidence.is_empty() {
            evidence_refs.insert(candidate.pane.id.clone(), candidate.evidence);
        }
        if !candidate.actions.is_empty() {
            prepared_actions.insert(candidate.pane.id.clone(), candidate.actions);
        }
        panes.push(candidate.pane);
    }

    JituxProjection {
        deck_title: deck_title.to_owned(),
        panes,
        rank_reasons,
        prepared_actions,
        evidence_refs,
        summary: summary.to_owned(),
    }
}

fn ignition_frames(
    session_id: &str,
    source: Option<&str>,
    projection: JituxProjection,
) -> Vec<JituxFrame> {
    let mut seq = 1;
    let mut frames = VecDeque::with_capacity(MAX_BACKLOG);
    frames.push_back(JituxFrame::DeckPatch {
        base: base(session_id, seq, JituxFrameSource::Projection),
        deck: DeckPatch {
            title: projection.deck_title.clone(),
            active: true,
            mode: DeckMode::MissionDeck,
        },
    });
    seq += 1;

    let pane_ids = projection
        .panes
        .iter()
        .map(|pane| pane.id.clone())
        .collect::<Vec<_>>();
    let focus_pane_id = pane_ids.first().cloned();

    for (index, pane) in projection.panes.iter().enumerate() {
        if index == 0 {
            frames.push_back(JituxFrame::CardGhost {
                base: base(session_id, seq, JituxFrameSource::Projection),
                pane: pane.clone(),
            });
        } else {
            frames.push_back(JituxFrame::PanePrepare {
                base: base(session_id, seq, JituxFrameSource::Projection),
                pane: pane.clone(),
                reason: prepare_reason(source, pane, &projection.rank_reasons),
            });
        }
        seq += 1;
    }

    frames.push_back(JituxFrame::DeckRankChanged {
        base: base(session_id, seq, JituxFrameSource::Projection),
        ordered_pane_ids: pane_ids.clone(),
        reasons: projection.rank_reasons.clone(),
    });
    seq += 1;
    if let Some(focus_pane_id) = focus_pane_id {
        frames.push_back(JituxFrame::FocusChange {
            base: base(session_id, seq, JituxFrameSource::Projection),
            pane_id: focus_pane_id.clone(),
            reason: focus_reason(&focus_pane_id, &projection),
        });
        seq += 1;
    }

    for pane in &projection.panes {
        if let Some(evidence) = projection.evidence_refs.get(&pane.id) {
            if !evidence.is_empty() {
                frames.push_back(JituxFrame::EvidenceAttach {
                    base: base(session_id, seq, JituxFrameSource::Projection),
                    pane_id: pane.id.clone(),
                    evidence: evidence.clone(),
                    freshness_ms: pane.freshness_ms,
                    confidence: Some(pane.confidence),
                });
                seq += 1;
            }
        }
        if let Some(actions) = projection.prepared_actions.get(&pane.id) {
            for action in actions {
                frames.push_back(JituxFrame::ActionReady {
                    base: base(session_id, seq, JituxFrameSource::Projection),
                    pane_id: pane.id.clone(),
                    action: action.clone(),
                });
                seq += 1;
            }
        }
        frames.push_back(JituxFrame::CardHydrated {
            base: base(session_id, seq, JituxFrameSource::Projection),
            pane_id: pane.id.clone(),
            prepared_tabs: pane.prepared_tabs.clone(),
        });
        seq += 1;
    }

    frames.push_back(JituxFrame::SessionDone {
        base: base(session_id, seq, JituxFrameSource::Projection),
        summary: projection.summary,
    });
    frames.into_iter().collect()
}

fn base(session_id: &str, seq: u64, source: JituxFrameSource) -> JituxFrameBase {
    JituxFrameBase {
        v: 1,
        session_id: session_id.to_owned(),
        seq,
        frame_id: format!("frame_{seq:04}"),
        emitted_at: Utc::now(),
        source,
        ttl_ms: Some(30_000),
    }
}

fn prepare_reason(source: Option<&str>, pane: &PaneVm, reasons: &[PaneRankReason]) -> String {
    let source = source.unwrap_or("local");
    reasons
        .iter()
        .find(|reason| reason.pane_id == pane.id)
        .map(|reason| {
            format!(
                "{} Warmed for {source} Mission Deck session.",
                reason.reason.explanation
            )
        })
        .unwrap_or_else(|| format!("{} warmed for {source} Mission Deck session.", pane.title))
}

fn focus_reason(pane_id: &str, projection: &JituxProjection) -> DeckRankReason {
    projection
        .rank_reasons
        .iter()
        .find(|reason| reason.pane_id == pane_id)
        .map(|reason| reason.reason.clone())
        .unwrap_or_else(|| DeckRankReason {
            score: 0.0,
            factors: DeckRankFactors {
                risk: 0.0,
                blockedness: 0.0,
                approval_expiry_pressure: 0.0,
                lease_pressure: 0.0,
                adapter_degraded_weight: 0.0,
                evidence_gap_weight: 0.0,
                user_query_relevance: 0.0,
                freshness: 0.0,
                downstream_blast_radius: 0.0,
            },
            explanation: "Focus pane came from the queue-blocker projection.".to_owned(),
        })
}

fn prompt_intent(prompt: Option<&str>) -> PromptIntent {
    let Some(prompt) = prompt else {
        return PromptIntent::SystemReport;
    };
    let prompt = prompt.to_lowercase();
    if prompt.contains("queue") || prompt.contains("blocking") || prompt.contains("blocker") {
        return PromptIntent::QueueBlockers;
    }
    if prompt.contains("new task")
        || prompt.contains("start a task")
        || prompt.contains("ask for a task")
        || prompt.contains("bug audit")
        || prompt.contains("fresh repo")
    {
        return PromptIntent::TaskDraft;
    }
    if prompt.contains("graph") || prompt.contains("code base") || prompt.contains("codebase") {
        return PromptIntent::CodeGraph;
    }
    if prompt.contains("jeryu") || prompt.contains("jankurai") {
        return PromptIntent::Jeryu;
    }
    PromptIntent::SystemReport
}
