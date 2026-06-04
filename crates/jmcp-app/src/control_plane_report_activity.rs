use super::helpers::*;
use jmcp_domain::{
    AuditLaneStatus, Evidence, HealthLevel, IncidentRecord, WorkOrder, WorkOrderStatus,
    WorkcellStatus,
};

pub(super) fn audit_lane_statuses(
    repos: &[String],
    work_orders: &[WorkOrder],
    evidence: &[Evidence],
    incidents: &[IncidentRecord],
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<AuditLaneStatus> {
    repos
        .iter()
        .map(|repo| audit_lane_status(repo, work_orders, evidence, incidents, now))
        .collect()
}

fn audit_lane_status(
    repo: &str,
    work_orders: &[WorkOrder],
    evidence: &[Evidence],
    incidents: &[IncidentRecord],
    now: chrono::DateTime<chrono::Utc>,
) -> AuditLaneStatus {
    let repo_work = work_orders
        .iter()
        .filter(|work_order| repo_for_work_order(work_order) == repo)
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
    let (health, reason) = audit_health_reason(incident, stuck, overdue, latest_evidence.is_some());

    AuditLaneStatus {
        repo: repo.to_owned(),
        lane: "jankurai.policy".to_owned(),
        health,
        reason,
        latest_evidence,
        rerun_command: rerun_command(repo),
    }
}

fn audit_health_reason(
    incident: Option<&IncidentRecord>,
    stuck: bool,
    overdue: bool,
    has_evidence: bool,
) -> (HealthLevel, String) {
    if let Some(incident) = incident {
        return (
            HealthLevel::Blocked,
            format!("Open incident: {}", incident.title),
        );
    }
    if stuck {
        return (
            HealthLevel::Blocked,
            "A failed or cancelled workcell needs review.".to_owned(),
        );
    }
    if overdue {
        return (
            HealthLevel::Watch,
            "Activity has been active for more than 30 minutes.".to_owned(),
        );
    }
    if !has_evidence {
        return (
            HealthLevel::Watch,
            "No recent audit, CI, or proof evidence observed.".to_owned(),
        );
    }
    (
        HealthLevel::Nominal,
        "Latest audit evidence is visible to JMCP.".to_owned(),
    )
}

pub(super) fn workcell_statuses(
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
        .map(|work_order| workcell_status(work_order, now))
        .collect()
}

fn workcell_status(work_order: &WorkOrder, now: chrono::DateTime<chrono::Utc>) -> WorkcellStatus {
    WorkcellStatus {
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
    }
}
