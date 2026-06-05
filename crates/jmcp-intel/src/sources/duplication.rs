//! `duplication` — repos with duplication/copy-code findings. Ships on a coarse
//! single-repo signal mined from the fleet-board `top_findings`; the cross-repo
//! `crossRepo` factor stays 0 until jankurai emits a `copy-code --json` report.

use async_trait::async_trait;
use chrono::Utc;
use jmcp_domain::HealthLevel;
use serde_json::json;

use crate::item::{IntelCard, IntelItem, IntelMetric, IntelSourceDescriptor};
use crate::query::{IntelQuery, Lens, Scope};
use crate::registry::{IntelContext, IntelSource};
use crate::scoring::{weighted_intel_score, WeightedFactor};
use crate::sources::degraded_item;
use crate::sources::fleet_board::read_fleet_board;

const DUP_KEYWORDS: [&str; 5] = ["dup", "copy", "clone", "redundan", "shape"];

pub struct DuplicationSource;

#[async_trait]
impl IntelSource for DuplicationSource {
    fn domain(&self) -> &str {
        "duplication"
    }

    fn descriptor(&self) -> IntelSourceDescriptor {
        IntelSourceDescriptor {
            domain: "duplication".to_owned(),
            title: "Code duplication".to_owned(),
            default_lens: Lens::Risk,
            lenses: vec![Lens::Risk, Lens::Opportunity, Lens::Attention],
            scopes: vec!["global".to_owned(), "repo".to_owned()],
        }
    }

    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        let (board, degraded) = read_fleet_board();
        if let Some(reason) = degraded {
            return vec![degraded_item("duplication", &reason, ctx.now)];
        }
        board
            .repos
            .iter()
            .filter(|repo| match &query.scope {
                Scope::Repo(name) => repo.name.eq_ignore_ascii_case(name),
                _ => true,
            })
            .filter_map(|repo| {
                let dup_findings: Vec<String> = repo
                    .top_findings
                    .iter()
                    .filter(|finding| {
                        let lower = finding.to_ascii_lowercase();
                        DUP_KEYWORDS.iter().any(|kw| lower.contains(kw))
                    })
                    .cloned()
                    .collect();
                if dup_findings.is_empty() {
                    return None;
                }
                Some(item_for(&repo.name, &dup_findings, ctx.now))
            })
            .collect()
    }
}

fn item_for(repo: &str, dup_findings: &[String], now: chrono::DateTime<Utc>) -> IntelItem {
    let count = dup_findings.len();
    let severe = dup_findings
        .iter()
        .any(|finding| finding.to_ascii_lowercase().contains("hard") || finding.to_ascii_lowercase().contains("high"));

    let factors = vec![
        WeightedFactor::new("cloneMass", 0.45, count as f32 / 3.0),
        WeightedFactor::new("crossRepo", 0.30, 0.0),
        WeightedFactor::new("severity", 0.15, if severe { 1.0 } else { 0.5 }),
        WeightedFactor::new("confidence", 0.10, 0.5),
    ];
    let (score, dominant) = weighted_intel_score(&factors);

    IntelItem {
        id: format!("duplication:{repo}"),
        domain: "duplication".to_owned(),
        subject: repo.to_owned(),
        score,
        factors,
        explanation: format!("{repo} ranks here because {dominant}; score {score:.2}."),
        health: if severe { HealthLevel::Degraded } else { HealthLevel::Watch },
        headline: format!(
            "{repo}: {count} duplication finding{}",
            if count == 1 { "" } else { "s" }
        ),
        card: IntelCard {
            title: format!("{repo} duplication"),
            kind: "duplication".to_owned(),
            metrics: vec![IntelMetric::new("findings", count.to_string())],
            badges: if severe { vec!["severe".to_owned()] } else { Vec::new() },
            actions: Vec::new(),
            viz: json!({ "type": "dupCluster", "clusters": count, "repos": [repo] }),
            detail: json!({ "findings": dup_findings }),
        },
        evidence: Vec::new(),
        updated_at: now,
    }
}
