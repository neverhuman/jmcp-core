#[path = "control_plane_helpers.rs"]
pub(crate) mod helpers;

use chrono::Utc;
use helpers::*;
use jmcp_domain::{
    AuditLaneStatus, ControlPlaneEventBusStatus, ControlPlaneSummary, Evidence, HealthLevel,
    IncidentRecord, InventoryCard, PersistencePolicyStatus, RepoControlStatus, SessionStreamStatus,
    VersionAutomationStatus, WorkOrder, WorkOrderStatus, WorkcellStatus,
};
use std::collections::BTreeSet;

use crate::{AppResult, AppState};

impl AppState {
    pub fn control_plane_summary(&self) -> AppResult<ControlPlaneSummary> {
        let generated_at = Utc::now();
        let work_orders = self.list_work_orders()?;
        let evidence = self.list_evidence()?;
        let inventory = self.inventory_cards()?;
        let incidents = self.incident_records()?;
        let event_watermark = self.event_watermark()?;
        let repos = registered_repos(&work_orders, &inventory, &incidents);
        let active_workcells = workcell_statuses(&work_orders, generated_at);
        let audit_lanes =
            audit_lane_statuses(&repos, &work_orders, &evidence, &incidents, generated_at);
        let repo_statuses = repo_statuses(
            &repos,
            &work_orders,
            &evidence,
            &active_workcells,
            &audit_lanes,
            generated_at,
        );
        let finding_count = audit_lanes
            .iter()
            .filter(|lane| lane.health != HealthLevel::Nominal)
            .count();

        Ok(ControlPlaneSummary {
            generated_at,
            event_watermark,
            event_bus: ControlPlaneEventBusStatus {
                append_only: true,
                stream_url: "/events".to_owned(),
                sources: vec![
                    "runnerd".to_owned(),
                    "agent_sessions".to_owned(),
                    "ci_lanes".to_owned(),
                    "audit_lanes".to_owned(),
                ],
            },
            repos: repo_statuses,
            active_workcells,
            audit_lanes,
            policy: PersistencePolicyStatus {
                sandbox_required: true,
                direct_persistence_allowed: false,
                pr_export_required: true,
                pty_default: "disabled_unless_interactive".to_owned(),
                finding_count,
            },
            versioning: version_automation_status(env!("CARGO_PKG_VERSION"), &work_orders),
            streams: session_streams(),
        })
    }
}

fn registered_repos(
    work_orders: &[WorkOrder],
    inventory: &[InventoryCard],
    incidents: &[IncidentRecord],
) -> Vec<String> {
    let mut repos = BTreeSet::new();
    for repo in ["JMCP", "Jeryu", "Jekko", "Jankurai", "Jailgun"] {
        repos.insert(repo.to_owned());
    }
    for card in inventory {
        if let Some(repo) = card.repo.as_deref() {
            repos.insert(normalize_repo(repo));
        }
    }
    for work_order in work_orders {
        repos.insert(repo_for_work_order(work_order));
    }
    for incident in incidents {
        if mentions_repo(&incident_text(incident), "VEOX") {
            repos.insert("VEOX".to_owned());
        }
    }
    repos.into_iter().collect()
}

fn repo_statuses(
    repos: &[String],
    work_orders: &[WorkOrder],
    evidence: &[Evidence],
    workcells: &[WorkcellStatus],
    audit_lanes: &[AuditLaneStatus],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<RepoControlStatus> {
    repos
        .iter()
        .map(|repo| {
            let repo_work = work_orders
                .iter()
                .filter(|work_order| repo_for_work_order(work_order) == *repo)
                .collect::<Vec<_>>();
            let repo_evidence = evidence_for_repo(repo, work_orders, evidence);
            let repo_workcells = workcells
                .iter()
                .filter(|workcell| workcell.repo == *repo)
                .collect::<Vec<_>>();
            let audit = audit_lanes
                .iter()
                .find(|lane| lane.repo == *repo && lane.lane == "jankurai.policy");
            let overdue_activity = repo_work
                .iter()
                .any(|work_order| is_overdue(work_order, now));
            let stuck_activity = repo_work.iter().any(|work_order| is_stuck(work_order));
            let health = match (
                audit.map(|lane| lane.health),
                stuck_activity,
                overdue_activity,
            ) {
                (Some(HealthLevel::Blocked), _, _) | (_, true, _) => HealthLevel::Blocked,
                (Some(HealthLevel::Degraded), _, _) => HealthLevel::Degraded,
                (Some(HealthLevel::Watch), _, _) | (_, _, true) => HealthLevel::Watch,
                _ => HealthLevel::Nominal,
            };

            RepoControlStatus {
                name: repo.clone(),
                health,
                current_version: env!("CARGO_PKG_VERSION").to_owned(),
                last_successful_main_ci: latest_evidence_uri(
                    &repo_evidence,
                    &["main", "ci", "success"],
                ),
                last_binary: latest_evidence_uri(&repo_evidence, &["binary", "artifact", "build"]),
                last_tests: latest_evidence_uri(
                    &repo_evidence,
                    &["test", "proof", "replay", "security"],
                ),
                latest_changed_files: changed_files_for_repo(repo, &repo_work),
                active_workcells: repo_workcells.len(),
                overdue_activity,
                stuck_activity,
                failing_audit: audit
                    .map(|lane| lane.health != HealthLevel::Nominal)
                    .unwrap_or(false),
                audit_reason: audit.and_then(|lane| {
                    (lane.health != HealthLevel::Nominal).then(|| lane.reason.clone())
                }),
                rerun_command: rerun_command(repo),
            }
        })
        .collect()
}

fn audit_lane_statuses(
    repos: &[String],
    work_orders: &[WorkOrder],
    evidence: &[Evidence],
    incidents: &[IncidentRecord],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<AuditLaneStatus> {
    repos
        .iter()
        .map(|repo| {
            let repo_work = work_orders
                .iter()
                .filter(|work_order| repo_for_work_order(work_order) == *repo)
                .collect::<Vec<_>>();
            let repo_evidence = evidence_for_repo(repo, work_orders, evidence);
            let incident = incidents.iter().find(|incident| {
                incident_is_open(incident) && mentions_repo(&incident_text(incident), repo)
            });
            let overdue = repo_work
                .iter()
                .any(|work_order| is_overdue(work_order, now));
            let stuck = repo_work.iter().any(|work_order| is_stuck(work_order));
            let latest_evidence = latest_evidence_uri(
                &repo_evidence,
                &["jankurai", "audit", "proof", "ci", "test"],
            );

            let (health, reason) = if let Some(incident) = incident {
                (
                    HealthLevel::Blocked,
                    format!("Open incident: {}", incident.title),
                )
            } else if stuck {
                (
                    HealthLevel::Blocked,
                    "A failed or cancelled workcell needs review.".to_owned(),
                )
            } else if overdue {
                (
                    HealthLevel::Watch,
                    format!("Activity has been active for more than 30 minutes."),
                )
            } else if latest_evidence.is_none() {
                (
                    HealthLevel::Watch,
                    "No recent audit, CI, or proof evidence observed.".to_owned(),
                )
            } else {
                (
                    HealthLevel::Nominal,
                    "Latest audit evidence is visible to JMCP.".to_owned(),
                )
            };

            AuditLaneStatus {
                repo: repo.clone(),
                lane: "jankurai.policy".to_owned(),
                health,
                reason,
                latest_evidence,
                rerun_command: rerun_command(repo),
            }
        })
        .collect()
}

fn workcell_statuses(
    work_orders: &[WorkOrder],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<WorkcellStatus> {
    work_orders
        .iter()
        .filter(|work_order| {
            !matches!(
                work_order.status,
                WorkOrderStatus::Completed | WorkOrderStatus::Cancelled
            )
        })
        .map(|work_order| WorkcellStatus {
            id: workcell_id(work_order),
            repo: repo_for_work_order(work_order),
            agent: match string_at(&work_order.task.payload, &["/metadata/submitted_by"]) {
                Some(agent) => agent,
                None => agent_for_kind(&work_order.task.kind),
            },
            task: work_order.task.kind.clone(),
            status: format!("{:?}", work_order.status).to_lowercase(),
            allowed_slice: allowed_slice(work_order),
            persistence: match string_at(
                &work_order.task.payload,
                &["/execution_boundary/persistence"],
            ) {
                Some(persistence) => persistence,
                None => "pr_export_only".to_owned(),
            },
            pty: match string_at(&work_order.task.payload, &["/execution_boundary/pty"]) {
                Some(pty) => pty,
                None => "pty_disabled".to_owned(),
            },
            updated_at: work_order.updated_at,
            overdue: is_overdue(work_order, now),
            stuck: is_stuck(work_order),
            rerun_command: rerun_command(&repo_for_work_order(work_order)),
        })
        .collect()
}

fn version_automation_status(current: &str, work_orders: &[WorkOrder]) -> VersionAutomationStatus {
    let impact = commit_impact(work_orders);
    let recommended = bump_version(current, impact);
    let reason = match impact {
        "major" => "Breaking or release-impact metadata was observed.".to_owned(),
        "minor" => "Feature, adapter, API, or control-plane work was observed.".to_owned(),
        _ => "Patch-safe evidence or maintenance work was observed.".to_owned(),
    };

    VersionAutomationStatus {
        current: current.to_owned(),
        recommended,
        impact: impact.to_owned(),
        reason,
        release_compatible: impact != "major",
        rollback_compatible: true,
    }
}

fn commit_impact(work_orders: &[WorkOrder]) -> &'static str {
    let mut saw_minor = false;
    for work_order in work_orders {
        let text = format!(
            "{} {}",
            work_order.task.kind.to_lowercase(),
            work_order.task.payload
        );
        if text.contains("breaking") || text.contains("\"impact\":\"major\"") {
            return "major";
        }
        if text.contains("adapter")
            || text.contains("api")
            || text.contains("control-plane")
            || text.contains("feature")
        {
            saw_minor = true;
        }
    }
    if saw_minor {
        "minor"
    } else {
        "patch"
    }
}

fn bump_version(current: &str, impact: &str) -> String {
    let mut parts = current
        .split('.')
        .filter_map(|part| part.parse::<u64>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    match impact {
        "major" => format!("{}.0.0", major + 1),
        "minor" => format!("{major}.{}.0", minor + 1),
        _ => format!("{major}.{minor}.{}", patch + 1),
    }
}

fn session_streams() -> Vec<SessionStreamStatus> {
    vec![
        SessionStreamStatus {
            name: "events".to_owned(),
            url: "/events".to_owned(),
            stdout_stderr: false,
            pty_input: false,
            interactive_only: false,
        },
        SessionStreamStatus {
            name: "work-orders".to_owned(),
            url: "/work-orders".to_owned(),
            stdout_stderr: false,
            pty_input: false,
            interactive_only: false,
        },
        SessionStreamStatus {
            name: "voice-sessions".to_owned(),
            url: "/voice-sessions".to_owned(),
            stdout_stderr: false,
            pty_input: false,
            interactive_only: false,
        },
    ]
}
