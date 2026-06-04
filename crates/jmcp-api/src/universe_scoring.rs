use jmcp_adapter_jeryu::EcosystemSnapshot;
use jmcp_domain::{HealthLevel, Lease, WorkOrder};
use std::collections::BTreeMap;
use uuid::Uuid;

pub(crate) fn ecosystem_tools_by_repo(
    ecosystem: &EcosystemSnapshot,
) -> BTreeMap<String, Vec<&jmcp_adapter_jeryu::EcosystemTool>> {
    let mut grouped: BTreeMap<String, Vec<&jmcp_adapter_jeryu::EcosystemTool>> = BTreeMap::new();
    for tool in ecosystem.tools.iter() {
        let repo = tool.repo.clone().unwrap_or_else(|| "local".to_owned());
        grouped.entry(repo).or_default().push(tool);
    }
    grouped
}

pub(crate) fn repo_coverage(current_task: &str, branch: &str, pool: &str) -> u8 {
    let mut observed = 0u32;
    if current_task != "unobserved" {
        observed += 1;
    }
    if branch != "unobserved" {
        observed += 1;
    }
    if pool != "unassigned" {
        observed += 1;
    }
    ((observed * 100) / 3) as u8
}

pub(crate) fn repo_score(
    tool_count: usize,
    coverage: u8,
    tools: &[&jmcp_adapter_jeryu::EcosystemTool],
) -> u8 {
    let penalties = tools.iter().fold(0i32, |sum, tool| {
        let health_penalty = match tool.health.as_deref() {
            Some("degraded") => 18,
            Some("blocked") => 22,
            Some("watch") => 8,
            _ => 0,
        };
        sum + health_penalty
    });
    let score = 46 + (coverage as i32 / 2) + (tool_count as i32 * 4) - penalties;
    score.clamp(0, 100) as u8
}

pub(crate) fn score_health(score: u8) -> HealthLevel {
    match score {
        85..=100 => HealthLevel::Nominal,
        65..=84 => HealthLevel::Watch,
        35..=64 => HealthLevel::Degraded,
        _ => HealthLevel::Blocked,
    }
}

pub(crate) fn placement_score(
    repo: &str,
    current_task: &str,
    branch: &str,
    pool: &str,
    work_orders: &[WorkOrder],
    lease_by_order: &BTreeMap<Uuid, &Lease>,
) -> u8 {
    let matching_orders = work_orders
        .iter()
        .filter(|order| order_matches_repo(order, repo))
        .count() as i32;
    let lease_bonus = lease_by_order.len() as i32;
    let coverage = repo_coverage(current_task, branch, pool) as i32;
    let score = 42 + coverage / 2 + matching_orders * 8 + lease_bonus * 2;
    score.clamp(0, 100) as u8
}

pub(crate) fn placement_degraded_reason(
    repo: &str,
    current_task: &str,
    branch: &str,
    pool: &str,
) -> Option<String> {
    let mut reasons = Vec::new();
    if current_task == "unobserved" {
        reasons.push(format!("{repo} current task not observed"));
    }
    if branch == "unobserved" {
        reasons.push(format!("{repo} branch not observed"));
    }
    if pool == "unassigned" {
        reasons.push(format!("{repo} pool not observed"));
    }
    if reasons.is_empty() {
        None
    } else {
        Some(reasons.join("; "))
    }
}

pub(crate) fn repo_degraded_reason(
    repo: &str,
    tool_count: usize,
    current_task: &str,
    branch: &str,
    pool: &str,
    ecosystem: &EcosystemSnapshot,
) -> Option<String> {
    let mut reasons = Vec::new();
    if tool_count == 0 {
        reasons.push(format!("{repo} has no observed ecosystem tools"));
    }
    if current_task == "unobserved" {
        reasons.push(format!("{repo} current task not observed"));
    }
    if branch == "unobserved" {
        reasons.push(format!("{repo} branch not observed"));
    }
    if pool == "unassigned" {
        reasons.push(format!("{repo} pool not observed"));
    }
    if !ecosystem.live && repo.eq_ignore_ascii_case("jeryu") {
        reasons.push(if ecosystem.degraded_reason.is_empty() {
            "Jeryu ecosystem unavailable".to_owned()
        } else {
            ecosystem.degraded_reason.clone()
        });
    }
    if reasons.is_empty() {
        None
    } else {
        Some(reasons.join("; "))
    }
}

pub(crate) fn find_work_order_for_repo<'a>(
    repo: &str,
    work_orders: &'a [WorkOrder],
) -> Option<&'a WorkOrder> {
    work_orders
        .iter()
        .filter(|order| order_matches_repo(order, repo))
        .max_by_key(|order| order.updated_at)
}

pub(crate) fn work_order_branch(order: &WorkOrder) -> Option<String> {
    let payload = match &order.task.payload {
        serde_json::Value::Object(map) => map,
        _ => return None,
    };
    for key in [
        "branch",
        "repo_branch",
        "repoBranch",
        "git_branch",
        "gitBranch",
    ] {
        if let Some(serde_json::Value::String(branch)) = payload.get(key) {
            if !branch.trim().is_empty() {
                return Some(branch.clone());
            }
        }
    }
    None
}

fn order_matches_repo(order: &WorkOrder, repo: &str) -> bool {
    let repo_lower = repo.to_ascii_lowercase();
    order.subject.to_ascii_lowercase().contains(&repo_lower)
        || order.task.kind.to_ascii_lowercase().contains(&repo_lower)
        || work_order_payload_contains(&order.task.payload, &repo_lower)
}

fn work_order_payload_contains(payload: &serde_json::Value, needle: &str) -> bool {
    match payload {
        serde_json::Value::Object(map) => map.values().any(|value| value_contains(value, needle)),
        _ => false,
    }
}

fn value_contains(value: &serde_json::Value, needle: &str) -> bool {
    match value {
        serde_json::Value::String(item) => item.to_ascii_lowercase().contains(needle),
        serde_json::Value::Array(items) => items.iter().any(|item| value_contains(item, needle)),
        serde_json::Value::Object(map) => map.values().any(|item| value_contains(item, needle)),
        _ => false,
    }
}
