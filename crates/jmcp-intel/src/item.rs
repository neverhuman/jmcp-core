//! A ranked unit of intel plus the structured payload the cockpit renders into a
//! card. [`IntelCard`] is deliberately generic (metrics + badges + actions + a
//! free-form `viz`/`detail`) so a new subject adds no new card *type* — only a new
//! `viz` shape the frontend `CardBody` registry already knows how to dispatch on.

use chrono::{DateTime, Utc};
use jmcp_domain::{Evidence, HealthLevel};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::query::Lens;
use crate::scoring::WeightedFactor;

/// A single labeled metric shown on a card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntelMetric {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trend: Option<String>,
}

impl IntelMetric {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            unit: None,
            trend: None,
        }
    }
}

/// A suggested action a card can offer — maps to a capability id + prefilled input
/// that flows through the gated broker when invoked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntelAction {
    pub label: String,
    pub capability: String,
    #[serde(default)]
    pub input: Value,
}

/// The renderable card payload. `kind` keys the frontend `CardBody`; `viz` carries
/// the per-kind mini-visual (ring/sparkline/liveTty/dupCluster/...).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntelCard {
    pub title: String,
    pub kind: String,
    #[serde(default)]
    pub metrics: Vec<IntelMetric>,
    #[serde(default)]
    pub badges: Vec<String>,
    #[serde(default)]
    pub actions: Vec<IntelAction>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub viz: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub detail: Value,
}

/// One ranked intel item for a subject.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntelItem {
    /// Stable id, e.g. `"repos:echoforge"`.
    pub id: String,
    /// The owning source domain.
    pub domain: String,
    /// Human label (repo name, agent key, ...).
    pub subject: String,
    /// 0..1 priority score from the domain scorer.
    pub score: f32,
    /// Per-factor breakdown behind `score`.
    pub factors: Vec<WeightedFactor>,
    /// One-line "ranks here because ..." explanation.
    pub explanation: String,
    pub health: HealthLevel,
    /// Speakable one-liner; the card mirrors this so TTS and visual agree.
    pub headline: String,
    pub card: IntelCard,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    pub updated_at: DateTime<Utc>,
}

/// What a source advertises about itself — drives the `/intel/catalog` and the
/// subject-catalog block of the brain capsule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntelSourceDescriptor {
    pub domain: String,
    pub title: String,
    pub default_lens: Lens,
    pub lenses: Vec<Lens>,
    pub scopes: Vec<String>,
}
