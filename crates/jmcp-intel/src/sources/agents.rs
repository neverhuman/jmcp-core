//! `agents` — live/recent agent runs, ranked by stuck/failed/diagnostic state.
//! `jekko-runs` and `jailgun-runs` are the same source pinned to a backend scope,
//! demonstrating that "just jekko runs" needs no bespoke code.

use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use jmcp_domain::{AgentSession, AgentSessionStatus, HealthLevel, ProcessObservation, ProcessStatus};
use serde_json::json;

use crate::item::{IntelCard, IntelItem, IntelMetric, IntelSourceDescriptor};
use crate::query::{IntelQuery, Lens, Scope};
use crate::registry::{IntelContext, IntelSource};
use crate::scoring::{weighted_intel_score, WeightedFactor};

/// Shared producer: all agent sessions, optionally filtered to one backend.
fn produce_agents(
    ctx: &IntelContext,
    domain: &str,
    scope: &Scope,
    pinned_backend: Option<&str>,
) -> Vec<IntelItem> {
    // A store read error is surfaced as a degraded marker (the trait is
    // infallible by design), never swallowed into an empty result.
    let sessions = match ctx.state.list_agent_sessions() {
        Ok(sessions) => sessions,
        Err(err) => return vec![crate::sources::degraded_item(domain, &err.to_string(), ctx.now)],
    };
    // Process observations only enrich; an unavailable read leaves them empty.
    let observations = match ctx.state.list_process_observations() {
        Ok(observations) => observations,
        Err(_) => Vec::new(),
    };
    let by_key: HashMap<&str, &ProcessObservation> = observations
        .iter()
        .map(|obs| (obs.process_key.as_str(), obs))
        .collect();

    let backend_filter = pinned_backend.map(str::to_owned).or_else(|| match scope {
        Scope::Backend(name) => Some(name.clone()),
        _ => None,
    });

    sessions
        .iter()
        .filter(|session| match &backend_filter {
            Some(backend) => session.provider.eq_ignore_ascii_case(backend),
            None => true,
        })
        .map(|session| {
            let observation = session
                .process_key
                .as_deref()
                .and_then(|key| by_key.get(key).copied());
            item_for(session, observation, ctx.now)
        })
        .collect()
}

fn item_for(
    session: &AgentSession,
    observation: Option<&ProcessObservation>,
    now: DateTime<Utc>,
) -> IntelItem {
    let stuck = observation
        .map(|obs| obs.stuck || obs.status == ProcessStatus::Stuck)
        .unwrap_or(false);
    let failed = matches!(session.status, AgentSessionStatus::Failed)
        || observation.map(|obs| obs.status == ProcessStatus::Failed).unwrap_or(false);
    let diagnostic = observation.and_then(|obs| obs.diagnostic_class.clone());
    let recency = jmcp_now::ranking::freshness_factor(session.updated_at, now);

    let factors = vec![
        WeightedFactor::new("stuck", 0.40, if stuck { 1.0 } else { 0.0 }),
        WeightedFactor::new("failed", 0.30, if failed { 1.0 } else { 0.0 }),
        WeightedFactor::new("diagnostic", 0.15, if diagnostic.is_some() { 1.0 } else { 0.0 }),
        WeightedFactor::new("recency", 0.15, recency),
    ];
    let (score, dominant) = weighted_intel_score(&factors);

    let active = matches!(
        session.status,
        AgentSessionStatus::Running | AgentSessionStatus::Starting | AgentSessionStatus::Waiting
    );
    let pulse = if active {
        "running"
    } else if failed {
        "failed"
    } else {
        "done"
    };
    let health = if failed || stuck {
        HealthLevel::Degraded
    } else if active {
        HealthLevel::Watch
    } else {
        HealthLevel::Nominal
    };

    let subject = session.subject.clone().unwrap_or_else(|| session.session_key.clone());
    let status = format!("{:?}", session.status).to_lowercase();
    let headline = format!(
        "{} [{}]: {status}{}",
        session.provider,
        subject,
        match &diagnostic {
            Some(class) => format!(" ({class})"),
            None => String::new(),
        }
    );

    let mut badges = vec![session.provider.clone()];
    if stuck {
        badges.push("stuck".to_owned());
    }
    if failed {
        badges.push("failed".to_owned());
    }

    IntelItem {
        id: format!("agents:{}", session.session_key),
        domain: "agents".to_owned(),
        subject,
        score,
        factors,
        explanation: format!("{} ranks here because {dominant}; score {score:.2}.", session.provider),
        health,
        headline,
        card: IntelCard {
            title: session.provider.clone(),
            kind: "live_agent".to_owned(),
            metrics: vec![
                IntelMetric::new("status", status),
                IntelMetric::new("provider", session.provider.clone()),
            ],
            badges,
            actions: Vec::new(),
            viz: json!({
                "type": "liveTty",
                "agentId": session.session_key,
                "streamUri": session.stream_uri,
                "tail": [],
                "pulse": pulse,
            }),
            detail: json!({ "processKey": session.process_key, "metadata": session.metadata }),
        },
        evidence: Vec::new(),
        updated_at: session.updated_at,
    }
}

pub struct AgentsSource;

#[async_trait]
impl IntelSource for AgentsSource {
    fn domain(&self) -> &str {
        "agents"
    }
    fn descriptor(&self) -> IntelSourceDescriptor {
        IntelSourceDescriptor {
            domain: "agents".to_owned(),
            title: "Live agents".to_owned(),
            default_lens: Lens::Attention,
            lenses: vec![Lens::Attention, Lens::Runs, Lens::Failures, Lens::Freshness],
            scopes: vec!["global".to_owned(), "backend".to_owned(), "agent".to_owned()],
        }
    }
    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        produce_agents(ctx, "agents", &query.scope, None)
    }
}

/// `jekko-runs` — agents pinned to the jekko backend.
pub struct JekkoRunsSource;

#[async_trait]
impl IntelSource for JekkoRunsSource {
    fn domain(&self) -> &str {
        "jekko-runs"
    }
    fn descriptor(&self) -> IntelSourceDescriptor {
        IntelSourceDescriptor {
            domain: "jekko-runs".to_owned(),
            title: "Jekko runs".to_owned(),
            default_lens: Lens::Runs,
            lenses: vec![Lens::Runs, Lens::Attention, Lens::Failures],
            scopes: vec!["global".to_owned()],
        }
    }
    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        produce_agents(ctx, "jekko-runs", &query.scope, Some("jekko"))
    }
}

/// `jailgun-runs` — agents pinned to the jailgun backend.
pub struct JailgunRunsSource;

#[async_trait]
impl IntelSource for JailgunRunsSource {
    fn domain(&self) -> &str {
        "jailgun-runs"
    }
    fn descriptor(&self) -> IntelSourceDescriptor {
        IntelSourceDescriptor {
            domain: "jailgun-runs".to_owned(),
            title: "Jailgun runs".to_owned(),
            default_lens: Lens::Runs,
            lenses: vec![Lens::Runs, Lens::Attention, Lens::Failures],
            scopes: vec!["global".to_owned()],
        }
    }
    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        produce_agents(ctx, "jailgun-runs", &query.scope, Some("jailgun"))
    }
}
