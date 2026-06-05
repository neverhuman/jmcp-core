//! `ci-bottlenecks` — pipelines ranked by CI age / gate failure. Ships on the
//! fleet-board CI-age signal; upgrades transparently when jeryu exposes job timings.

use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;

use crate::item::{IntelCard, IntelItem, IntelMetric, IntelSourceDescriptor};
use crate::query::{IntelQuery, Lens, Scope};
use crate::registry::{IntelContext, IntelSource};
use crate::scoring::{weighted_intel_score, WeightedFactor};
use crate::sources::fleet_board::{read_fleet_board, FleetRepo};
use crate::sources::{degraded_item, health_from_score};

const CI_AGE_WINDOW_SECS: f32 = 3.0 * 86_400.0;

pub struct CiBottlenecksSource;

#[async_trait]
impl IntelSource for CiBottlenecksSource {
    fn domain(&self) -> &str {
        "ci-bottlenecks"
    }

    fn descriptor(&self) -> IntelSourceDescriptor {
        IntelSourceDescriptor {
            domain: "ci-bottlenecks".to_owned(),
            title: "CI / pipeline bottlenecks".to_owned(),
            default_lens: Lens::Slowness,
            lenses: vec![Lens::Slowness, Lens::Failures, Lens::Attention],
            scopes: vec!["global".to_owned(), "repo".to_owned()],
        }
    }

    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        let (board, degraded) = read_fleet_board();
        if let Some(reason) = degraded {
            return vec![degraded_item("ci-bottlenecks", &reason, ctx.now)];
        }
        board
            .repos
            .iter()
            .filter(|repo| match &query.scope {
                Scope::Repo(name) => repo.name.eq_ignore_ascii_case(name),
                _ => true,
            })
            .map(|repo| item_for(repo, ctx.now))
            .collect()
    }
}

fn item_for(repo: &FleetRepo, now: chrono::DateTime<Utc>) -> IntelItem {
    let age = repo.main_ci_age_seconds.unwrap_or(0).max(0);
    let gate = match &repo.jeryu_gate {
        Some(gate) => gate.clone(),
        None => String::new(),
    };
    let gate_failed = {
        let lower = gate.to_ascii_lowercase();
        lower.contains("block") || lower.contains("fail") || lower.contains("red")
    };

    let ci_age = if repo.ci_configured {
        age as f32 / CI_AGE_WINDOW_SECS
    } else {
        0.7
    };
    let factors = vec![
        WeightedFactor::new("ciAge", 0.50, ci_age),
        WeightedFactor::new("gateFailed", 0.30, if gate_failed { 1.0 } else { 0.0 }),
        WeightedFactor::new("noCi", 0.20, if repo.ci_configured { 0.0 } else { 1.0 }),
    ];
    let (score, dominant) = weighted_intel_score(&factors);

    let age_min = (age / 60).max(0);
    let ci_label = if repo.ci_configured {
        format!("{age_min} min since last CI")
    } else {
        "CI not configured".to_owned()
    };
    let headline = format!("{}: {ci_label}", repo.name);

    let mut badges = Vec::new();
    if !repo.ci_configured {
        badges.push("no-ci".to_owned());
    }
    if gate_failed {
        badges.push(format!("gate:{gate}"));
    }

    IntelItem {
        id: format!("ci-bottlenecks:{}", repo.name),
        domain: "ci-bottlenecks".to_owned(),
        subject: repo.name.clone(),
        score,
        factors,
        explanation: format!("{} ranks here because {dominant}; score {score:.2}.", repo.name),
        health: if gate_failed {
            jmcp_domain::HealthLevel::Degraded
        } else {
            health_from_score(repo.score.unwrap_or(100))
        },
        headline,
        card: IntelCard {
            title: format!("{} CI", repo.name),
            kind: "ci_bottleneck".to_owned(),
            metrics: vec![
                IntelMetric::new("age", format!("{age_min} min")),
                IntelMetric::new("gate", if gate.is_empty() { "n/a".to_owned() } else { gate.clone() }),
            ],
            badges,
            actions: Vec::new(),
            viz: json!({ "type": "sparkline", "points": [age_min], "unit": "min", "p95": age_min }),
            detail: json!({ "ciConfigured": repo.ci_configured, "gate": gate }),
        },
        evidence: Vec::new(),
        updated_at: now,
    }
}
