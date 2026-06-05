use chrono::Utc;
use jmcp_adapter_jeryu::EcosystemSnapshot;
use jmcp_domain::{
    AgentSession, AgentSessionStatus, CardLod, CounterValue, DeckRankFactors, DeckRankReason,
    JituxEvidenceRef, PaneCounter, PaneKind, PanePreview, PaneRisk, PaneStatus, PaneVm,
    PreparedAction, PreparedTab, ProcessObservation, ProcessStatus, WorkOrder, WorkOrderStatus,
};

use crate::routes_fleet_board::{FleetBoardPayload, FleetBoardRepo};

#[derive(Clone)]
pub(crate) struct PaneCandidate {
    pub(crate) pane: PaneVm,
    pub(crate) priority: i32,
    pub(crate) reason: String,
    pub(crate) evidence: Vec<JituxEvidenceRef>,
    pub(crate) actions: Vec<PreparedAction>,
}

pub(crate) fn jeryu_overview_candidate(
    board: &FleetBoardPayload,
    ecosystem: &EcosystemSnapshot,
    agent_sessions: &[AgentSession],
    process_observations: &[ProcessObservation],
) -> PaneCandidate {
    let workers = agent_sessions
        .iter()
        .filter(|session| is_active_session(session))
        .count()
        + process_observations
            .iter()
            .filter(|process| is_active_process(process))
            .count();
    let issue_count = board
        .repos
        .iter()
        .filter(|repo| repo_issue_text(repo).is_some())
        .count();
    let worst_score = board.repos.iter().filter_map(|repo| repo.score).min();
    PaneCandidate {
        pane: pane_vm(
            "jeryu:overview",
            PaneKind::Jeryu,
            "Jeryu overview",
            if issue_count > 0 || !ecosystem.live {
                PaneRisk::High
            } else {
                PaneRisk::Medium
            },
            &format!(
                "{} Jeryu sources: {} repos, {workers} active workers, {issue_count} priority issues.",
                if ecosystem.live { "Live" } else { "Degraded" },
                board.repos.len()
            ),
            vec![
                if ecosystem.live { "ecosystem_live" } else { "ecosystem_degraded" }.to_owned(),
                "fleet-board".to_owned(),
                "overview".to_owned(),
            ],
            vec![
                number_counter("repos", board.repos.len() as i64),
                number_counter("workers", workers as i64),
                text_counter(
                    "worstScore",
                    worst_score
                        .map(|score| score.to_string())
                        .unwrap_or_else(|| "n/a".to_owned()),
                ),
            ],
            vec![PreparedTab::Systems, PreparedTab::Evidence, PreparedTab::Raw],
        ),
        priority: 980,
        reason: "Jeryu overview aggregates live fleet-board, ecosystem, and worker source coverage.".to_owned(),
        evidence: vec![evidence_ref(
            "jeryu-overview-sources",
            "Jeryu overview live source aggregation",
            "jmcp://jitux/jeryu/overview",
        )],
        actions: Vec::new(),
    }
}

pub(crate) fn fleet_graph_candidate(board: &FleetBoardPayload) -> PaneCandidate {
    PaneCandidate {
        pane: pane_vm(
            "graph:fleet-score",
            PaneKind::Jeryu,
            "Fleet score figure",
            if board.totals.below_threshold > 0 {
                PaneRisk::High
            } else {
                PaneRisk::Low
            },
            &format!(
                "{}/{} repos audited; average score {}.",
                board.totals.audited,
                board.totals.repo_count,
                board
                    .totals
                    .average_score
                    .map(|score| format!("{score:.1}"))
                    .unwrap_or_else(|| "n/a".to_owned())
            ),
            vec![
                "cached_graph".to_owned(),
                board.schema.clone(),
                "fleet-board".to_owned(),
            ],
            vec![
                text_counter(
                    "min",
                    board
                        .totals
                        .min_score
                        .map(|score| score.to_string())
                        .unwrap_or_else(|| "n/a".to_owned()),
                ),
                text_counter(
                    "avg",
                    board
                        .totals
                        .average_score
                        .map(|score| format!("{score:.1}"))
                        .unwrap_or_else(|| "n/a".to_owned()),
                ),
                number_counter("below", board.totals.below_threshold as i64),
            ],
            vec![
                PreparedTab::Systems,
                PreparedTab::Evidence,
                PreparedTab::Raw,
            ],
        ),
        priority: 720,
        reason: "Fleet score figure is built only from the live fleet-board payload.".to_owned(),
        evidence: vec![evidence_ref(
            "fleet-board-score-figure",
            "Fleet-board score figure",
            "jmcp://fleet-board/score-figure",
        )],
        actions: Vec::new(),
    }
}

pub(crate) fn repo_candidate(repo: &FleetBoardRepo) -> PaneCandidate {
    PaneCandidate {
        pane: pane_vm(
            &format!("repo:{}", repo.name),
            PaneKind::Jeryu,
            &format!("{} repo", repo.name),
            if repo.score.unwrap_or(100) < 65 {
                PaneRisk::High
            } else if repo.score_freshness == "outdated" {
                PaneRisk::Medium
            } else {
                PaneRisk::Low
            },
            &format!(
                "{} on {}; gate {}; score {}.",
                repo.path,
                repo.branch.as_deref().unwrap_or("unobserved branch"),
                repo.jeryu_gate,
                repo.score
                    .map(|score| score.to_string())
                    .unwrap_or_else(|| "n/a".to_owned())
            ),
            vec![
                repo.score_freshness.clone(),
                repo.jeryu_gate.clone(),
                repo.host.clone().unwrap_or_else(|| "local".to_owned()),
                if repo.runner_busy {
                    "runner_busy"
                } else {
                    "runner_idle"
                }
                .to_owned(),
            ],
            vec![
                text_counter(
                    "score",
                    repo.score
                        .map(|score| score.to_string())
                        .unwrap_or_else(|| "n/a".to_owned()),
                ),
                number_counter("runners", repo.active_runner_count as i64),
                number_counter(
                    "dirty",
                    repo.dirty_files.unwrap_or(repo.dirty.unwrap_or(0)) as i64,
                ),
            ],
            vec![
                PreparedTab::Systems,
                PreparedTab::Evidence,
                PreparedTab::Raw,
            ],
        ),
        priority: if repo.runner_busy || repo.active_runner_count > 0 {
            740
        } else {
            620
        },
        reason: "Repo cards are emitted only from fleet-board repo records.".to_owned(),
        evidence: vec![evidence_ref(
            &format!("fleet-board-repo-{}", repo.name),
            &format!("{} fleet-board repo record", repo.name),
            &format!("jmcp://fleet-board/repos/{}", repo.name),
        )],
        actions: Vec::new(),
    }
}

pub(crate) fn repo_issue_candidate(repo: &FleetBoardRepo) -> Option<PaneCandidate> {
    let text = repo_issue_text(repo)?;
    let failed_remote = repo_failed_remote(repo);
    let high = failed_remote
        || repo_has_cap(repo)
        || repo_hard_findings(repo) > 0
        || repo.score.unwrap_or(100) < 65;
    Some(PaneCandidate {
        pane: pane_vm(
            &format!("issue:fleet:{}", repo.name),
            PaneKind::Jeryu,
            &format!("{} priority issue", repo.name),
            if high {
                PaneRisk::High
            } else {
                PaneRisk::Medium
            },
            &text,
            repo_issue_labels(repo),
            vec![
                text_counter(
                    "score",
                    repo.score
                        .map(|score| score.to_string())
                        .unwrap_or_else(|| "n/a".to_owned()),
                ),
                number_counter(
                    "caps",
                    repo.caps_count.unwrap_or(repo.caps.len() as i32) as i64,
                ),
                number_counter("hard", repo_hard_findings(repo) as i64),
            ],
            vec![
                PreparedTab::Systems,
                PreparedTab::Evidence,
                PreparedTab::Raw,
            ],
        ),
        priority: if failed_remote {
            990
        } else if repo_has_cap(repo) || repo_hard_findings(repo) > 0 {
            960
        } else {
            820
        },
        reason: if failed_remote {
            "Failed GitHub or remote-push signals rank first because external delivery is blocked."
                .to_owned()
        } else {
            "Jankurai caps, hard findings, stale scores, and broken Jeryu gates are high-priority repo signals.".to_owned()
        },
        evidence: vec![evidence_ref(
            &format!("fleet-board-issue-{}", repo.name),
            &format!("{} fleet-board issue record", repo.name),
            &format!("jmcp://fleet-board/repos/{}/issues", repo.name),
        )],
        actions: Vec::new(),
    })
}

pub(crate) fn repo_opportunity_candidate(repo: &FleetBoardRepo) -> Option<PaneCandidate> {
    let task = repo_opportunity_text(repo)?;
    if repo.active_runner_count == 0 || repo.runner_busy {
        return None;
    }
    Some(PaneCandidate {
        pane: pane_vm(
            &format!("task:opportunity:{}", repo.name),
            PaneKind::Autonomy,
            &format!("{} runner opportunity", repo.name),
            if repo_has_cap(repo) || repo_hard_findings(repo) > 0 || repo.score.unwrap_or(100) < 65 {
                PaneRisk::High
            } else {
                PaneRisk::Medium
            },
            &format!(
                "{}; source-backed next task: {task}.",
                repo.runner_hint
                    .clone()
                    .unwrap_or_else(|| format!("{} local runners, idle", repo.active_runner_count))
            ),
            vec![
                "runner_idle".to_owned(),
                repo.name.clone(),
                repo.jeryu_gate.clone(),
                repo.score_freshness.clone(),
            ],
            vec![
                number_counter("runners", repo.active_runner_count as i64),
                text_counter(
                    "score",
                    repo.score
                        .map(|score| score.to_string())
                        .unwrap_or_else(|| "n/a".to_owned()),
                ),
                number_counter("caps", repo.caps_count.unwrap_or(repo.caps.len() as i32) as i64),
                number_counter("hard", repo_hard_findings(repo) as i64),
            ],
            vec![PreparedTab::Evidence, PreparedTab::Raw],
        ),
        priority: repo_opportunity_priority(repo),
        reason: "Runner opportunity cards require live fleet-board idle capacity plus a repo issue, cap, gate, score, or tool opportunity from the same record.".to_owned(),
        evidence: vec![evidence_ref(
            &format!("fleet-board-runner-opportunity-{}", repo.name),
            &format!("{} fleet-board runner capacity", repo.name),
            &format!("jmcp://fleet-board/repos/{}/runner-opportunity", repo.name),
        )],
        actions: Vec::new(),
    })
}

pub(crate) fn repo_graph_candidate(repo: &FleetBoardRepo) -> PaneCandidate {
    let source = first_non_empty(&repo.top_findings)
        .or_else(|| first_non_empty(&repo.top_tool_opportunities))
        .unwrap_or_else(|| "no findings in fleet-board record".to_owned());
    PaneCandidate {
        pane: pane_vm(
            &format!("graph:repo:{}", repo.name),
            PaneKind::Jeryu,
            &format!("{} graph cache", repo.name),
            if repo_has_cap(repo) || first_non_empty(&repo.top_findings).is_some() {
                PaneRisk::High
            } else {
                PaneRisk::Low
            },
            &format!("{} cached graph source: {source}.", repo.name),
            vec![
                "cached".to_owned(),
                repo.score_freshness.clone(),
                repo.jeryu_gate.clone(),
            ],
            vec![
                number_counter("findings", non_empty_count(&repo.top_findings) as i64),
                number_counter("opps", non_empty_count(&repo.top_tool_opportunities) as i64),
                text_counter(
                    "score",
                    repo.score
                        .map(|score| score.to_string())
                        .unwrap_or_else(|| "n/a".to_owned()),
                ),
            ],
            vec![
                PreparedTab::Systems,
                PreparedTab::Evidence,
                PreparedTab::Raw,
            ],
        ),
        priority: if repo_has_cap(repo) || first_non_empty(&repo.top_findings).is_some() {
            850
        } else {
            560
        },
        reason: "Code graph cards use cached fleet-board graph and finding records only."
            .to_owned(),
        evidence: vec![evidence_ref(
            &format!("fleet-board-graph-{}", repo.name),
            &format!("{} fleet-board graph cache", repo.name),
            &format!("jmcp://fleet-board/repos/{}/graph", repo.name),
        )],
        actions: Vec::new(),
    }
}

pub(crate) fn ecosystem_graph_candidate(ecosystem: &EcosystemSnapshot) -> PaneCandidate {
    PaneCandidate {
        pane: pane_vm(
            "graph:ecosystem-tools",
            PaneKind::Jeryu,
            "Ecosystem tool graph",
            PaneRisk::Low,
            &format!(
                "{} ecosystem tool nodes are cached from live Jeryu.",
                ecosystem.tools.len()
            ),
            vec![
                "ecosystem".to_owned(),
                "tool_nodes".to_owned(),
                "cached".to_owned(),
            ],
            vec![number_counter("tools", ecosystem.tools.len() as i64)],
            vec![
                PreparedTab::Systems,
                PreparedTab::Evidence,
                PreparedTab::Raw,
            ],
        ),
        priority: 540,
        reason: "Tool graph cards use observed ecosystem tool records only.".to_owned(),
        evidence: vec![evidence_ref(
            "jeryu-ecosystem-tool-graph",
            "Jeryu ecosystem tool graph",
            "jmcp://ecosystem/tools",
        )],
        actions: Vec::new(),
    }
}

pub(crate) fn agent_session_candidate(session: &AgentSession) -> PaneCandidate {
    PaneCandidate {
        pane: pane_vm(
            &format!("worker:session:{}", session.id),
            PaneKind::Jeryu,
            session.subject.as_deref().unwrap_or(&session.session_key),
            if session.status == AgentSessionStatus::Failed {
                PaneRisk::High
            } else if session.status == AgentSessionStatus::Waiting {
                PaneRisk::Medium
            } else {
                PaneRisk::Low
            },
            &format!(
                "{} session {:?}; stream {}.",
                session.provider,
                session.status,
                session.stream_uri.as_deref().unwrap_or("unobserved")
            ),
            vec![
                session.provider.clone(),
                format!("{:?}", session.status).to_lowercase(),
                session
                    .process_key
                    .clone()
                    .unwrap_or_else(|| "process_unobserved".to_owned()),
            ],
            vec![
                text_counter("started", session.started_at.to_rfc3339()),
                text_counter("updated", session.updated_at.to_rfc3339()),
            ],
            vec![PreparedTab::Systems, PreparedTab::Raw],
        ),
        priority: if session.status == AgentSessionStatus::Failed {
            920
        } else if session.status == AgentSessionStatus::Running {
            760
        } else {
            620
        },
        reason: "Agent session cards are emitted only from live agent-session records.".to_owned(),
        evidence: Vec::new(),
        actions: Vec::new(),
    }
}

pub(crate) fn process_candidate(process: &ProcessObservation) -> PaneCandidate {
    let failed = process.stuck || process.status == ProcessStatus::Failed;
    PaneCandidate {
        pane: pane_vm(
            &format!("terminal:process:{}", process.id),
            PaneKind::Jeryu,
            &process.process_key,
            if failed {
                PaneRisk::High
            } else {
                PaneRisk::Low
            },
            &format!(
                "{:?}{}; {}.",
                process.status,
                if process.stuck { " and stuck" } else { "" },
                process.command.as_deref().unwrap_or("command not captured")
            ),
            vec![
                format!("{:?}", process.status).to_lowercase(),
                process
                    .pty
                    .clone()
                    .unwrap_or_else(|| "pty_unobserved".to_owned()),
                process
                    .diagnostic_class
                    .clone()
                    .unwrap_or_else(|| "diagnostic_unobserved".to_owned()),
            ],
            vec![
                text_counter("stuck", if process.stuck { "yes" } else { "no" }),
                text_counter("updated", process.updated_at.to_rfc3339()),
            ],
            vec![PreparedTab::Systems, PreparedTab::Raw],
        ),
        priority: if failed { 950 } else { 700 },
        reason:
            "Process cards rank high when live process observations report stuck or failed state."
                .to_owned(),
        evidence: Vec::new(),
        actions: Vec::new(),
    }
}

pub(crate) fn work_order_candidate(order: &WorkOrder) -> PaneCandidate {
    PaneCandidate {
        pane: pane_vm(
            &format!("work:{}", order.id),
            PaneKind::Queue,
            &order.task.kind,
            if matches!(order.status, WorkOrderStatus::Failed) {
                PaneRisk::High
            } else if matches!(order.status, WorkOrderStatus::AwaitingApproval) {
                PaneRisk::Medium
            } else {
                PaneRisk::Low
            },
            &format!("{} is {:?}; subject {}.", order.id, order.status, order.subject),
            vec![format!("{:?}", order.status).to_lowercase(), order.subject.clone()],
            vec![
                number_counter("evidence", order.evidence.len() as i64),
                text_counter("updated", order.updated_at.to_rfc3339()),
            ],
            vec![PreparedTab::Evidence, PreparedTab::Raw],
        ),
        priority: if matches!(order.status, WorkOrderStatus::Failed) {
            900
        } else if matches!(order.status, WorkOrderStatus::AwaitingApproval) {
            760
        } else {
            540
        },
        reason: "Work cards are emitted only from live work-order records and rank failed or blocked work first.".to_owned(),
        evidence: Vec::new(),
        actions: Vec::new(),
    }
}

pub(crate) fn degraded_candidate(source: &str, reason: &str, priority: i32) -> PaneCandidate {
    PaneCandidate {
        pane: pane_vm(
            &format!("degraded:{source}"),
            PaneKind::AdapterHealth,
            &format!("{source} unavailable"),
            PaneRisk::Medium,
            &format!(
                "{source} did not provide live data: {}.",
                if reason.trim().is_empty() {
                    "source unavailable"
                } else {
                    reason
                }
            ),
            vec!["degraded_source".to_owned(), source.to_owned()],
            vec![number_counter("cards", 0)],
            vec![PreparedTab::Systems, PreparedTab::Raw],
        ),
        priority,
        reason: "Degraded-source cards are explicit placeholders for unavailable sources and never stand in for live data.".to_owned(),
        evidence: Vec::new(),
        actions: Vec::new(),
    }
}

pub(crate) fn pane_vm(
    id: &str,
    kind: PaneKind,
    title: &str,
    risk: PaneRisk,
    headline: &str,
    chips: Vec<String>,
    counters: Vec<PaneCounter>,
    prepared_tabs: Vec<PreparedTab>,
) -> PaneVm {
    PaneVm {
        id: id.to_owned(),
        kind,
        title: title.to_owned(),
        rank: 0.0,
        risk,
        status: PaneStatus::Warm,
        lod: CardLod::Preview,
        confidence: 0.9,
        freshness_ms: Some(15_000),
        preview: PanePreview {
            headline: headline.to_owned(),
            chips: chips
                .into_iter()
                .filter(|chip| !chip.trim().is_empty())
                .take(8)
                .collect(),
            counters,
        },
        prepared_tabs,
    }
}

pub(crate) fn number_counter(label: &str, value: i64) -> PaneCounter {
    PaneCounter {
        label: label.to_owned(),
        value: CounterValue::Number(value),
    }
}

pub(crate) fn text_counter(label: &str, value: impl Into<String>) -> PaneCounter {
    PaneCounter {
        label: label.to_owned(),
        value: CounterValue::Text(value.into()),
    }
}

pub(crate) fn evidence_ref(id: &str, label: &str, uri: &str) -> JituxEvidenceRef {
    JituxEvidenceRef {
        id: id.to_owned(),
        label: label.to_owned(),
        uri: uri.to_owned(),
        captured_at: Utc::now(),
    }
}

pub(crate) fn rank_reason(priority: i32, explanation: &str, risk: PaneRisk) -> DeckRankReason {
    DeckRankReason {
        score: (priority as f32 / 1000.0).min(1.0),
        factors: DeckRankFactors {
            risk: match risk {
                PaneRisk::High => 1.0,
                PaneRisk::Medium => 0.55,
                PaneRisk::Low => 0.2,
            },
            blockedness: if priority >= 900 { 0.9 } else { 0.3 },
            approval_expiry_pressure: 0.0,
            lease_pressure: 0.0,
            adapter_degraded_weight: if explanation.contains("degraded") {
                0.9
            } else {
                0.2
            },
            evidence_gap_weight: if explanation.contains("missing")
                || explanation.contains("unavailable")
            {
                0.8
            } else {
                0.25
            },
            user_query_relevance: 1.0,
            freshness: 0.75,
            downstream_blast_radius: if priority >= 900 { 0.85 } else { 0.4 },
        },
        explanation: explanation.to_owned(),
    }
}

fn first_non_empty(values: &[String]) -> Option<String> {
    values
        .iter()
        .find(|value| !value.trim().is_empty())
        .cloned()
}

fn non_empty_count(values: &[String]) -> usize {
    values
        .iter()
        .filter(|value| !value.trim().is_empty())
        .count()
}

fn repo_has_cap(repo: &FleetBoardRepo) -> bool {
    !repo.caps.is_empty() || repo.caps_count.unwrap_or(0) > 0
}

fn repo_hard_findings(repo: &FleetBoardRepo) -> i32 {
    repo.hard_findings.unwrap_or(0)
}

fn repo_gate_bad(repo: &FleetBoardRepo) -> bool {
    repo.jeryu_gate != "green" && repo.jeryu_gate != "pass"
}

fn repo_score_stale(repo: &FleetBoardRepo) -> bool {
    repo.score_freshness == "outdated" || repo.score_freshness == "unscored"
}

fn repo_failed_remote(repo: &FleetBoardRepo) -> bool {
    repo.host.as_deref() == Some("github")
        && (repo_gate_bad(repo)
            || repo
                .top_findings
                .iter()
                .any(|finding| contains_any(finding, &["github", "push", "pr", "ci", "remote"])))
}

fn repo_issue_text(repo: &FleetBoardRepo) -> Option<String> {
    let has_issue = repo_has_cap(repo)
        || repo_hard_findings(repo) > 0
        || repo_gate_bad(repo)
        || repo_score_stale(repo)
        || repo_failed_remote(repo)
        || repo.score.unwrap_or(100) < 65;
    if !has_issue {
        return None;
    }
    first_non_empty(&repo.top_findings)
        .or_else(|| repo_opportunity_text(repo))
        .or_else(|| {
            Some(format!(
                "{} needs attention: {}.",
                repo.name,
                repo_issue_labels(repo).join(", ")
            ))
        })
}

fn repo_issue_labels(repo: &FleetBoardRepo) -> Vec<String> {
    let mut labels = Vec::new();
    if repo_failed_remote(repo) {
        labels.push("github_remote_failure".to_owned());
    }
    if repo_has_cap(repo) {
        labels.push("jankurai_cap".to_owned());
    }
    if repo_hard_findings(repo) > 0 {
        labels.push("hard_findings".to_owned());
    }
    if repo_gate_bad(repo) {
        labels.push(format!("gate_{}", repo.jeryu_gate));
    }
    if repo_score_stale(repo) {
        labels.push(repo.score_freshness.clone());
    }
    if repo.score.unwrap_or(100) < 65 {
        labels.push("score_below_threshold".to_owned());
    }
    labels
}

fn repo_opportunity_text(repo: &FleetBoardRepo) -> Option<String> {
    if let Some(finding) = first_non_empty(&repo.top_findings) {
        return Some(finding);
    }
    if let Some(cap) = first_non_empty(&repo.caps) {
        return Some(format!("Jankurai cap: {cap}"));
    }
    let hard_findings = repo_hard_findings(repo);
    if hard_findings > 0 {
        return Some(format!(
            "{hard_findings} hard Jankurai finding{}",
            if hard_findings == 1 { "" } else { "s" }
        ));
    }
    if repo_gate_bad(repo) {
        return Some(format!("Jeryu gate: {}", repo.jeryu_gate));
    }
    if repo_score_stale(repo) {
        return Some(format!("refresh {} Jankurai score", repo.score_freshness));
    }
    if repo.score.unwrap_or(100) < 65 {
        return Some(format!("raise Jankurai score {}", repo.score.unwrap_or(0)));
    }
    first_non_empty(&repo.top_tool_opportunities)
        .map(|opportunity| format!("tool opportunity: {opportunity}"))
}

fn repo_opportunity_priority(repo: &FleetBoardRepo) -> i32 {
    if repo_failed_remote(repo) {
        945
    } else if repo_has_cap(repo) || repo_hard_findings(repo) > 0 {
        905
    } else if repo_gate_bad(repo) {
        880
    } else if repo.score.unwrap_or(100) < 65 || repo_score_stale(repo) {
        840
    } else {
        700
    }
}

pub(crate) fn is_active_session(session: &AgentSession) -> bool {
    matches!(
        session.status,
        AgentSessionStatus::Running | AgentSessionStatus::Waiting | AgentSessionStatus::Failed
    )
}

pub(crate) fn is_active_process(process: &ProcessObservation) -> bool {
    process.stuck
        || matches!(
            process.status,
            ProcessStatus::Running | ProcessStatus::Stuck | ProcessStatus::Failed
        )
}

pub(crate) fn has_jeryu_text(text: &str) -> bool {
    contains_any(text, &["jeryu", "jankurai"])
}

fn contains_any(text: &str, needles: &[&str]) -> bool {
    let lower = text.to_lowercase();
    needles.iter().any(|needle| lower.contains(needle))
}
