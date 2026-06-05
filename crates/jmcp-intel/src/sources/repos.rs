//! `repos` — repositories needing attention, scored from the fleet-board file.

use async_trait::async_trait;
use chrono::Utc;
use jmcp_domain::Evidence;
use serde_json::json;

use crate::item::{IntelAction, IntelCard, IntelItem, IntelMetric, IntelSourceDescriptor};
use crate::query::{IntelQuery, Lens, Scope};
use crate::registry::{IntelContext, IntelSource};
use crate::scoring::{weighted_intel_score, WeightedFactor};
use crate::sources::fleet_board::{fleet_board_path, read_fleet_board, FleetRepo};
use crate::sources::{degraded_item, epoch_to_utc, health_from_score};

const CI_OVERDUE_WINDOW_SECS: f32 = 7.0 * 86_400.0;

pub struct ReposSource;

#[async_trait]
impl IntelSource for ReposSource {
    fn domain(&self) -> &str {
        "repos"
    }

    fn descriptor(&self) -> IntelSourceDescriptor {
        IntelSourceDescriptor {
            domain: "repos".to_owned(),
            title: "Repos needing attention".to_owned(),
            default_lens: Lens::Attention,
            lenses: vec![Lens::Attention, Lens::Risk, Lens::Freshness],
            scopes: vec!["global".to_owned(), "repo".to_owned()],
        }
    }

    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        let (board, degraded) = read_fleet_board();
        if let Some(reason) = degraded {
            return vec![degraded_item("repos", &reason, ctx.now)];
        }
        board
            .repos
            .iter()
            .filter(|repo| scope_matches(repo, &query.scope))
            .map(|repo| item_for(repo, ctx.now))
            .collect()
    }
}

fn scope_matches(repo: &FleetRepo, scope: &Scope) -> bool {
    match scope {
        Scope::Repo(name) => repo.name.eq_ignore_ascii_case(name),
        _ => true,
    }
}

fn item_for(repo: &FleetRepo, now: chrono::DateTime<Utc>) -> IntelItem {
    let score = repo.score.unwrap_or(100);
    let hard = repo.hard_findings.unwrap_or(0).max(0);
    let dirty = repo.dirty_files.unwrap_or(0).max(0);
    let freshness_state = repo.score_freshness.as_deref().unwrap_or("unknown");

    let below_threshold = ((65 - score).max(0) as f32) / 35.0;
    let hard_findings = hard as f32 / 5.0;
    let score_overdue = match freshness_state {
        "outdated" => 1.0,
        "unscored" => 0.6,
        _ => 0.0,
    };
    let ci_overdue = if !repo.ci_configured {
        0.5
    } else {
        match repo.main_ci_age_seconds {
            Some(age) => age.max(0) as f32 / CI_OVERDUE_WINDOW_SECS,
            None => 0.0,
        }
    };
    let dirty_factor = dirty as f32 / 20.0;
    let recency = repo
        .last_commit_epoch
        .and_then(epoch_to_utc)
        .map(|when| jmcp_now::ranking::freshness_factor(when, now))
        .unwrap_or(0.0);

    let factors = vec![
        WeightedFactor::new("belowThreshold", 0.30, below_threshold),
        WeightedFactor::new("hardFindings", 0.25, hard_findings),
        WeightedFactor::new("scoreOverdue", 0.15, score_overdue),
        WeightedFactor::new("ciOverdue", 0.15, ci_overdue),
        WeightedFactor::new("dirty", 0.10, dirty_factor),
        WeightedFactor::new("recency", 0.05, recency),
    ];
    let (score_value, dominant) = weighted_intel_score(&factors);

    let mut badges = Vec::new();
    if score < 65 {
        badges.push("below-threshold".to_owned());
    }
    if hard > 0 {
        badges.push(format!("{hard} hard"));
    }
    if freshness_state == "outdated" {
        badges.push("score-overdue".to_owned());
    }
    if dirty > 0 {
        badges.push(format!("{dirty} dirty"));
    }

    let ci_label = match (repo.ci_configured, repo.main_ci_age_seconds) {
        (false, _) => "no CI".to_owned(),
        (true, Some(age)) => format!("CI {}", humanize_age(age)),
        (true, None) => "CI clean".to_owned(),
    };
    let headline = format!(
        "{}: score {score}, {hard} hard finding{}, {ci_label}",
        repo.name,
        if hard == 1 { "" } else { "s" }
    );

    let metrics = vec![
        IntelMetric::new("score", score.to_string()),
        IntelMetric::new("hard findings", hard.to_string()),
        IntelMetric::new("dirty", dirty.to_string()),
        IntelMetric::new("ci", ci_label.clone()),
    ];

    IntelItem {
        id: format!("repos:{}", repo.name),
        domain: "repos".to_owned(),
        subject: repo.name.clone(),
        score: score_value,
        factors,
        explanation: format!("{} ranks here because {dominant}; score {score_value:.2}.", repo.name),
        health: health_from_score(score),
        headline,
        card: IntelCard {
            title: repo.name.clone(),
            kind: "repo_attention".to_owned(),
            metrics,
            badges,
            actions: vec![IntelAction {
                label: "Audit".to_owned(),
                capability: "jankurai.audit".to_owned(),
                input: json!({ "repo": repo.name }),
            }],
            viz: json!({ "type": "ring", "value": score, "max": 100, "label": "score" }),
            detail: json!({ "topFindings": repo.top_findings, "branch": repo.branch }),
        },
        evidence: vec![Evidence {
            kind: "fleet-board".to_owned(),
            uri: format!("file://{}", fleet_board_path().display()),
            captured_at: now,
        }],
        updated_at: now,
    }
}

fn humanize_age(seconds: i64) -> String {
    let seconds = seconds.max(0);
    if seconds < 3600 {
        format!("{}m ago", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h ago", seconds / 3600)
    } else {
        format!("{}d ago", seconds / 86_400)
    }
}
