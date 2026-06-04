use super::helpers::*;
use jmcp_domain::{
    AuditLaneStatus, Evidence, HealthLevel, IncidentRecord, InventoryCard, RepoControlStatus,
    WorkOrder, WorkcellStatus,
};
use std::collections::BTreeSet;

pub(super) fn registered_repos(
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

pub(super) fn repo_statuses(
    repos: &[String],
    work_orders: &[WorkOrder],
    evidence: &[Evidence],
    workcells: &[WorkcellStatus],
    audit_lanes: &[AuditLaneStatus],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<RepoControlStatus> {
    repos
        .iter()
        .map(|repo| repo_status(repo, work_orders, evidence, workcells, audit_lanes, now))
        .collect()
}

fn repo_status(
    repo: &str,
    work_orders: &[WorkOrder],
    evidence: &[Evidence],
    workcells: &[WorkcellStatus],
    audit_lanes: &[AuditLaneStatus],
    now: chrono::DateTime<chrono::Utc>,
) -> RepoControlStatus {
    let repo_work = work_orders
        .iter()
        .filter(|work_order| repo_for_work_order(work_order) == repo)
        .collect::<Vec<_>>();
    let repo_evidence = evidence_for_repo(repo, work_orders, evidence);
    let repo_workcells = workcells
        .iter()
        .filter(|workcell| workcell.repo == repo)
        .collect::<Vec<_>>();
    let audit = audit_lanes
        .iter()
        .find(|lane| lane.repo == repo && lane.lane == "jankurai.policy");
    let overdue_activity = repo_work
        .iter()
        .any(|work_order| is_overdue(work_order, now));
    let stuck_activity = repo_work.iter().any(|work_order| is_stuck(work_order));
    let health = repo_health(audit, stuck_activity, overdue_activity);
    let failing_audit = match audit {
        Some(lane) => lane.health != HealthLevel::Nominal,
        None => false,
    };

    RepoControlStatus {
        name: repo.to_owned(),
        health,
        current_version: env!("CARGO_PKG_VERSION").to_owned(),
        last_successful_main_ci: latest_evidence_uri(&repo_evidence, &["main", "ci", "success"]),
        last_binary: latest_evidence_uri(&repo_evidence, &["binary", "artifact", "build"]),
        last_tests: latest_evidence_uri(&repo_evidence, &["test", "proof", "replay", "security"]),
        latest_changed_files: changed_files_for_repo(repo, &repo_work),
        active_workcells: repo_workcells.len(),
        overdue_activity,
        stuck_activity,
        failing_audit,
        audit_reason: audit
            .and_then(|lane| (lane.health != HealthLevel::Nominal).then(|| lane.reason.clone())),
        rerun_command: rerun_command(repo),
    }
}

fn repo_health(
    audit: Option<&AuditLaneStatus>,
    stuck_activity: bool,
    overdue_activity: bool,
) -> HealthLevel {
    match (
        audit.map(|lane| lane.health),
        stuck_activity,
        overdue_activity,
    ) {
        (Some(HealthLevel::Blocked), _, _) | (_, true, _) => HealthLevel::Blocked,
        (Some(HealthLevel::Degraded), _, _) => HealthLevel::Degraded,
        (Some(HealthLevel::Watch), _, _) | (_, _, true) => HealthLevel::Watch,
        _ => HealthLevel::Nominal,
    }
}
