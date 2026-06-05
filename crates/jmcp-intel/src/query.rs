//! The query axes the grammar maps onto: a `subject` (which source), a [`Lens`]
//! (how to rank/interpret), and a [`Scope`] (what slice). These are intentionally
//! small, closed sets — the open, growing axis is the set of registered subjects.

use serde::{Deserialize, Serialize};

/// How a subject's items are ranked / interpreted. Closed set; each source
/// declares which lenses it supports and a default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lens {
    /// Highest priority / most needs-attention first. The default everywhere.
    #[default]
    Attention,
    /// Slowest / most-degraded first (CI, pipelines, load).
    Slowness,
    /// Most recent activity first.
    Freshness,
    /// Highest opportunity / value first (tool gaps).
    Opportunity,
    /// Worst health / lowest score first.
    Risk,
    /// Active executions / runs.
    Runs,
    /// Failures first.
    Failures,
    /// Plain status roll-up.
    Status,
}

impl Lens {
    /// Parse a wire/query string into a lens, if recognized.
    pub fn parse(raw: &str) -> Option<Lens> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "attention" | "needs" => Some(Lens::Attention),
            "slowness" | "bottlenecks" | "slow" | "latency" => Some(Lens::Slowness),
            "freshness" | "recent" => Some(Lens::Freshness),
            "opportunity" | "opportunities" | "gaps" => Some(Lens::Opportunity),
            "risk" | "worst" => Some(Lens::Risk),
            "runs" | "executions" => Some(Lens::Runs),
            "failures" | "failed" | "broken" => Some(Lens::Failures),
            "status" => Some(Lens::Status),
            _ => None,
        }
    }
}

/// The slice of a subject to look at. Closed set of forms; `value` carries the
/// target for the parameterized variants.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum Scope {
    /// The whole fleet / everything.
    #[default]
    Global,
    /// A single repository by name.
    Repo(String),
    /// A single agent/run by key.
    Agent(String),
    /// A single backend/provider (jekko, jailgun, jeryu, ...).
    Backend(String),
    /// A free-text relevance bias (e.g. the current voice utterance).
    Query(String),
}

impl Scope {
    /// Parse `"global"`, `"repo:foo"`, `"backend:jekko"`, `"agent:abc"`,
    /// or `"query:..."`. Unrecognized input falls back to [`Scope::Global`].
    pub fn parse(raw: &str) -> Scope {
        let raw = raw.trim();
        if raw.is_empty() || raw.eq_ignore_ascii_case("global") {
            return Scope::Global;
        }
        match raw.split_once(':') {
            Some((kind, value)) => {
                let value = value.trim().to_owned();
                match kind.trim().to_ascii_lowercase().as_str() {
                    "repo" => Scope::Repo(value),
                    "agent" => Scope::Agent(value),
                    "backend" | "provider" => Scope::Backend(value),
                    "query" => Scope::Query(value),
                    _ => Scope::Global,
                }
            }
            None => Scope::Global,
        }
    }
}

fn default_limit() -> usize {
    12
}

/// A request to a single intel source.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntelQuery {
    /// The subject / source domain id (e.g. `"repos"`).
    pub subject: String,
    /// Ranking lens; `None` means the source's default.
    #[serde(default)]
    pub lens: Option<Lens>,
    /// Which slice to look at.
    #[serde(default)]
    pub scope: Scope,
    /// Top-N cap on returned items.
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Optional current voice utterance, for relevance bias.
    #[serde(default)]
    pub relevance: Option<String>,
}

impl IntelQuery {
    /// A default attention-lens, global-scope query for a subject.
    pub fn for_subject(subject: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            lens: None,
            scope: Scope::Global,
            limit: default_limit(),
            relevance: None,
        }
    }
}
