use crate::microtasks::MICROTASK_COUNT;
use crate::runtime_health::{
    local_gpu_inventory_health, local_model_inventory_health, local_speech_inventory_health,
};
use jmcp_domain::{
    Evidence, IncidentRecord, IncidentState, InventoryCard, InventoryCardKind, WorkOrder,
    WorkOrderStatus,
};
use serde_json::Value;
use std::path::Path;
use uuid::Uuid;

pub(super) fn evidence_for_repo(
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

pub(super) fn latest_evidence_uri(evidence: &[Evidence], needles: &[&str]) -> Option<String> {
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

pub(super) fn changed_files_for_repo(repo: &str, work_orders: &[&WorkOrder]) -> Vec<String> {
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

pub(super) fn workcell_id(work_order: &WorkOrder) -> String {
    format!("{}::{}", work_order.subject, work_order.id)
}

pub(super) fn allowed_slice(work_order: &WorkOrder) -> Vec<String> {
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

pub(super) fn repo_for_work_order(work_order: &WorkOrder) -> String {
    match repo_hint_for_work_order(work_order) {
        Some(repo) => repo,
        None => normalize_repo(&work_order.subject),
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

pub(super) fn string_at(payload: &Value, pointers: &[&str]) -> Option<String> {
    pointers.iter().find_map(|pointer| {
        payload
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    })
}

pub(super) fn agent_for_kind(kind: &str) -> String {
    match kind {
        "jmcp.mcp" | "jmcp.ask" | "jmcp.plan" => "jmcp.control-plane".to_owned(),
        "jeryu.codegraph.query" | "jeryu.ci.evidence" => "jeryu.runtime".to_owned(),
        "jekko.reason" | "zyal.run" => "jekko.superworkflow".to_owned(),
        "jailgun.run" => "jailgun.dispatch".to_owned(),
        _ => "jmcp.scheduler".to_owned(),
    }
}

pub(super) fn normalize_repo(repo: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use jmcp_domain::{Task, WorkOrderStatus};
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

pub(super) fn incident_is_open(incident: &IncidentRecord) -> bool {
    !matches!(
        incident.state,
        IncidentState::Mitigated | IncidentState::Closed
    )
}

pub(super) fn incident_text(incident: &IncidentRecord) -> String {
    format!(
        "{} {} {} {} {}",
        incident.title,
        incident.quarantine_scope,
        incident.containment,
        incident.notes.join(" "),
        incident
            .related_work_orders
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    )
}

pub(super) fn mentions_repo(text: &str, repo: &str) -> bool {
    text.to_lowercase().contains(&repo.to_lowercase())
}

pub(super) fn is_overdue(work_order: &WorkOrder, now: chrono::DateTime<chrono::Utc>) -> bool {
    matches!(
        work_order.status,
        WorkOrderStatus::Submitted | WorkOrderStatus::Leased | WorkOrderStatus::AwaitingApproval
    ) && work_order.updated_at < now - chrono::Duration::minutes(30)
}

pub(super) fn is_stuck(work_order: &WorkOrder) -> bool {
    matches!(
        work_order.status,
        WorkOrderStatus::Failed | WorkOrderStatus::Cancelled
    )
}

pub(super) fn rerun_command(repo: &str) -> String {
    match repo {
        "JMCP" => "just jankurai-local".to_owned(),
        "Jankurai" => "just score".to_owned(),
        _ => "just jankurai-local".to_owned(),
    }
}

pub(crate) fn with_runtime_inventory(mut cards: Vec<InventoryCard>) -> Vec<InventoryCard> {
    for card in runtime_inventory_cards() {
        if !cards.iter().any(|existing| existing.name == card.name) {
            cards.push(card);
        }
    }
    cards
}

pub(super) fn runtime_inventory_cards() -> Vec<InventoryCard> {
    let gpu = local_gpu_inventory_health();
    let models = local_model_inventory_health();
    let speech = local_speech_inventory_health();
    vec![
        InventoryCard {
            id: uuid("55555555-5555-4555-8555-555555555554"),
            kind: InventoryCardKind::Tool,
            name: "jmcp.microtask-planner".to_owned(),
            owner: "jmcp".to_owned(),
            allowed_uses: vec!["plan microtasks".to_owned(), "route work-orders".to_owned()],
            disallowed_uses: vec![
                "direct persistent mutation".to_owned(),
                "unreviewed execution".to_owned(),
            ],
            cost: "local scheduler budget".to_owned(),
            tests: vec!["cargo test -p jmcp-app".to_owned()],
            safety_case: "Microtask planner stays inside JMCP-owned execution and replay lanes."
                .to_owned(),
            health: models.health,
            repo: Some("JMCP".to_owned()),
            provider: Some("jmcp".to_owned()),
            queue: Some(MICROTASK_COUNT as u32),
        },
        InventoryCard {
            id: uuid("55555555-5555-4555-8555-555555555555"),
            kind: InventoryCardKind::Tool,
            name: "jmcp.attention.policy".to_owned(),
            owner: "jmcp".to_owned(),
            allowed_uses: vec![
                "rank attention packets".to_owned(),
                "surface decisions".to_owned(),
            ],
            disallowed_uses: vec!["expose raw secrets".to_owned()],
            cost: "local reasoning budget".to_owned(),
            tests: vec!["cargo test -p jmcp-attention".to_owned()],
            safety_case: "Attention policy only sorts and gates locally persisted packets."
                .to_owned(),
            health: gpu.health,
            repo: Some("JMCP".to_owned()),
            provider: Some("jmcp".to_owned()),
            queue: None,
        },
        InventoryCard {
            id: uuid("55555555-5555-4555-8555-555555555556"),
            kind: InventoryCardKind::Tool,
            name: "jmcp.voice.assistant".to_owned(),
            owner: "jmcp".to_owned(),
            allowed_uses: vec!["voice intake".to_owned(), "text intake".to_owned()],
            disallowed_uses: vec!["direct browser exfiltration".to_owned()],
            cost: "voice transcription budget".to_owned(),
            tests: vec!["npm test --workspace @jmcp/cockpit".to_owned()],
            safety_case: "Voice assistant remains local and only records approved responses."
                .to_owned(),
            health: speech.health,
            repo: Some("JMCP".to_owned()),
            provider: Some("jmcp".to_owned()),
            queue: None,
        },
    ]
}

fn uuid(value: &str) -> Uuid {
    match Uuid::parse_str(value) {
        Ok(uuid) => uuid,
        Err(_) => Uuid::new_v4(),
    }
}
