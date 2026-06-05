//! `tool-gaps` — tools that could be built, ranked from the fleet-board
//! `top_tool_opportunities` per repo (weighted by recent activity).

use async_trait::async_trait;
use chrono::Utc;
use jmcp_domain::HealthLevel;
use serde_json::json;

use crate::item::{IntelCard, IntelItem, IntelMetric, IntelSourceDescriptor};
use crate::query::{IntelQuery, Lens, Scope};
use crate::registry::{IntelContext, IntelSource};
use crate::scoring::{weighted_intel_score, WeightedFactor};
use crate::sources::degraded_item;
use crate::sources::epoch_to_utc;
use crate::sources::fleet_board::{read_fleet_board, FleetRepo};

pub struct ToolGapsSource;

#[async_trait]
impl IntelSource for ToolGapsSource {
    fn domain(&self) -> &str {
        "tool-gaps"
    }

    fn descriptor(&self) -> IntelSourceDescriptor {
        IntelSourceDescriptor {
            domain: "tool-gaps".to_owned(),
            title: "Tools that could be built".to_owned(),
            default_lens: Lens::Opportunity,
            lenses: vec![Lens::Opportunity, Lens::Attention],
            scopes: vec!["global".to_owned(), "repo".to_owned()],
        }
    }

    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        let (board, degraded) = read_fleet_board();
        if let Some(reason) = degraded {
            return vec![degraded_item("tool-gaps", &reason, ctx.now)];
        }
        board
            .repos
            .iter()
            .filter(|repo| match &query.scope {
                Scope::Repo(name) => repo.name.eq_ignore_ascii_case(name),
                _ => true,
            })
            .filter(|repo| !repo.top_tool_opportunities.is_empty())
            .map(|repo| item_for(repo, ctx.now))
            .collect()
    }
}

fn item_for(repo: &FleetRepo, now: chrono::DateTime<Utc>) -> IntelItem {
    let opportunities = &repo.top_tool_opportunities;
    let count = opportunities.len();
    let activity = repo
        .last_commit_epoch
        .and_then(epoch_to_utc)
        .map(|when| jmcp_now::ranking::freshness_factor(when, now))
        .unwrap_or(0.0);

    let factors = vec![
        WeightedFactor::new("opportunityCount", 0.35, count as f32 / 3.0),
        WeightedFactor::new("activity", 0.25, activity),
        WeightedFactor::new("coverageGap", 0.25, 0.5),
        WeightedFactor::new("demand", 0.15, 0.0),
    ];
    let (score, dominant) = weighted_intel_score(&factors);

    IntelItem {
        id: format!("tool-gaps:{}", repo.name),
        domain: "tool-gaps".to_owned(),
        subject: repo.name.clone(),
        score,
        factors,
        explanation: format!("{} ranks here because {dominant}; score {score:.2}.", repo.name),
        health: HealthLevel::Watch,
        headline: format!(
            "{}: {count} tool opportunit{}",
            repo.name,
            if count == 1 { "y" } else { "ies" }
        ),
        card: IntelCard {
            title: format!("{} tool gaps", repo.name),
            kind: "tool_gap".to_owned(),
            metrics: vec![IntelMetric::new("opportunities", count.to_string())],
            badges: Vec::new(),
            actions: Vec::new(),
            viz: json!({ "type": "list", "items": opportunities }),
            detail: json!({ "opportunities": opportunities }),
        },
        evidence: Vec::new(),
        updated_at: now,
    }
}
