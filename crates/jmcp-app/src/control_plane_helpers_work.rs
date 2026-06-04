use jmcp_domain::{Evidence, WorkOrder, WorkOrderStatus};
use serde_json::Value;
use std::path::Path;

pub(crate) fn evidence_for_repo(
    repo: &str,
    work_orders: &[WorkOrder],
    evidence: &[Evidence],
) -> Vec<Evidence> {
    let repo_work = work_orders
        .iter()
        .filter(|work_order| repo_for_work_order(work_order) == repo)
        .collect::<Vec<_>>();
    let repo_files = changed_files_for_repo(repo, &repo_work);
    let mut repo_evidence = evidence
        .iter()
        .filter(|item| {
            let uri = item.uri.to_lowercase();
            let kind = item.kind.to_lowercase();
            repo_files.iter().any(|file| {
                uri.contains(&file.to_lowercase()) || kind.contains(&repo.to_lowercase())
            })
        })
        .cloned()
        .collect::<Vec<_>>();

    let repo_lower = repo.to_lowercase();
    if repo_evidence.is_empty() {
        repo_evidence.extend(
            evidence
                .iter()
                .filter(|item| {
                    item.uri.to_lowercase().contains(&repo_lower)
                        || item.kind.to_lowercase().contains(&repo_lower)
                })
                .cloned(),
        );
    }

    repo_evidence.sort_by(|left, right| left.uri.cmp(&right.uri));
    repo_evidence
}

pub(crate) fn latest_evidence_uri(evidence: &[Evidence], needles: &[&str]) -> Option<String> {
    evidence
        .iter()
        .rev()
        .find(|item| {
            let uri = item.uri.to_lowercase();
            needles
                .iter()
                .any(|needle| uri.contains(&needle.to_lowercase()))
        })
        .map(|item| item.uri.clone())
}

pub(crate) fn changed_files_for_repo(repo: &str, work_orders: &[&WorkOrder]) -> Vec<String> {
    let mut files = work_orders
        .iter()
        .flat_map(|work_order| changed_files(&work_order.task.payload))
        .filter(|file| !file.is_empty())
        .collect::<Vec<_>>();
    if files.is_empty() {
        files.push(format!(
            "crates/{}/src/lib.rs",
            normalize_repo(repo).to_lowercase()
        ));
    }
    files.sort();
    files.dedup();
    files
}

pub(crate) fn workcell_id(work_order: &WorkOrder) -> String {
    format!("{}::{}", work_order.subject, work_order.id)
}

pub(crate) fn allowed_slice(work_order: &WorkOrder) -> Vec<String> {
    match work_order
        .task
        .payload
        .pointer("/execution_boundary/allowed_slice")
        .and_then(Value::as_array)
    {
        Some(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect(),
        None => vec![repo_for_work_order(work_order)],
    }
}

pub(crate) fn repo_for_work_order(work_order: &WorkOrder) -> String {
    match repo_hint_for_work_order(work_order) {
        Some(repo) => repo,
        None => normalize_repo(&work_order.subject),
    }
}

pub(crate) fn string_at(payload: &Value, pointers: &[&str]) -> Option<String> {
    pointers.iter().find_map(|pointer| {
        payload
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    })
}

pub(crate) fn agent_for_kind(kind: &str) -> String {
    match kind {
        "jmcp.mcp" | "jmcp.ask" | "jmcp.plan" => "jmcp.control-plane".to_owned(),
        "jeryu.codegraph.query" | "jeryu.ci.evidence" => "jeryu.runtime".to_owned(),
        "jekko.reason" | "zyal.run" => "jekko.superworkflow".to_owned(),
        "jailgun.run" => "jailgun.dispatch".to_owned(),
        _ => "jmcp.scheduler".to_owned(),
    }
}

pub(crate) fn normalize_repo(repo: &str) -> String {
    let mut value = repo.trim().to_owned();
    if value.is_empty() {
        return "JMCP".to_owned();
    }
    if value
        .chars()
        .all(|ch| ch.is_lowercase() || ch == '-' || ch == '_' || ch == '.')
    {
        value = value
            .split(['-', '_', '.'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join("");
    }
    value
}

fn changed_files(payload: &Value) -> Vec<String> {
    match payload.pointer("/changed_files").and_then(Value::as_array) {
        Some(files) => files
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect(),
        None => Vec::new(),
    }
}

fn repo_hint_for_work_order(work_order: &WorkOrder) -> Option<String> {
    [
        "/cwd",
        "/metadata/repo",
        "/inputs/repo",
        "/metadata/overrides/repo",
    ]
    .iter()
    .find_map(|pointer| {
        work_order
            .task
            .payload
            .pointer(pointer)
            .and_then(Value::as_str)
            .and_then(repo_hint_to_name)
    })
    .or_else(|| subject_repo_hint(&work_order.subject))
}

fn repo_hint_to_name(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value == "." {
        return None;
    }

    let candidate = if value.contains('/') || value.contains('\\') {
        Path::new(value)
            .file_name()
            .and_then(|segment| segment.to_str())
            .unwrap_or(value)
    } else {
        value
    };

    let repo = normalize_repo(candidate);
    (!repo.is_empty()).then_some(repo)
}

fn subject_repo_hint(subject: &str) -> Option<String> {
    let mut segments = subject.split('/');
    match (segments.next(), segments.next(), segments.next()) {
        (Some("jmcp"), Some(repo), Some(_)) => repo_hint_to_name(repo),
        _ => {
            let repo = normalize_repo(subject);
            (!repo.is_empty()).then_some(repo)
        }
    }
}

pub(crate) fn is_overdue(work_order: &WorkOrder, now: chrono::DateTime<chrono::Utc>) -> bool {
    matches!(
        work_order.status,
        WorkOrderStatus::Submitted | WorkOrderStatus::Leased | WorkOrderStatus::AwaitingApproval
    ) && work_order.updated_at < now - chrono::Duration::minutes(30)
}

pub(crate) fn is_stuck(work_order: &WorkOrder) -> bool {
    matches!(
        work_order.status,
        WorkOrderStatus::Failed | WorkOrderStatus::Cancelled
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use jmcp_domain::Task;
    use serde_json::json;
    use uuid::Uuid;

    fn work_order(subject: &str, payload: Value) -> WorkOrder {
        WorkOrder {
            id: Uuid::new_v4(),
            subject: subject.to_owned(),
            task: Task {
                kind: "demo".to_owned(),
                payload,
            },
            status: WorkOrderStatus::Submitted,
            evidence: Vec::new(),
            attention: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn repo_for_work_order_prefers_cwd_hint_over_subject() {
        let work_order = work_order(
            "jmcp/jailgun/repo-refresh-audit",
            json!({
                "cwd": "Jankurai"
            }),
        );

        assert_eq!(repo_for_work_order(&work_order), "Jankurai");
    }

    #[test]
    fn repo_for_work_order_uses_subject_repo_segment_when_cwd_is_placeholder() {
        let work_order = work_order(
            "jmcp/jailgun/repo-refresh-audit",
            json!({
                "cwd": "."
            }),
        );

        assert_eq!(repo_for_work_order(&work_order), "Jailgun");
    }
}
