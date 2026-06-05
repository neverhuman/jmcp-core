//! The registered intel sources. Each is a small [`crate::IntelSource`] impl that
//! reads existing in-process state or local files and ranks with the shared scorer.

pub mod agents;
pub mod ci_bottlenecks;
pub mod duplication;
pub mod fleet_board;
pub mod repos;
pub mod tool_gaps;

use chrono::{DateTime, Utc};
use jmcp_domain::HealthLevel;
use serde_json::Value;

use crate::item::{IntelCard, IntelItem};

/// The single marker item a source returns when its backend/data is unavailable.
/// Detected by the snapshot via `card.kind == "degraded"`.
pub fn degraded_item(domain: &str, reason: &str, now: DateTime<Utc>) -> IntelItem {
    IntelItem {
        id: format!("{domain}:degraded"),
        domain: domain.to_owned(),
        subject: format!("{domain} (degraded)"),
        score: 0.0,
        factors: Vec::new(),
        explanation: format!("{domain} intel is degraded: {reason}"),
        health: HealthLevel::Degraded,
        headline: format!("{domain} intel unavailable: {reason}"),
        card: IntelCard {
            title: format!("{domain} unavailable"),
            kind: "degraded".to_owned(),
            metrics: Vec::new(),
            badges: vec!["degraded".to_owned()],
            actions: Vec::new(),
            viz: Value::Null,
            detail: Value::Null,
        },
        evidence: Vec::new(),
        updated_at: now,
    }
}

/// Map a 0..100 governance score onto a health band.
pub fn health_from_score(score: i64) -> HealthLevel {
    match score {
        s if s >= 80 => HealthLevel::Nominal,
        s if s >= 65 => HealthLevel::Watch,
        s if s >= 50 => HealthLevel::Degraded,
        _ => HealthLevel::Blocked,
    }
}

/// Convert a unix epoch (seconds) to a UTC datetime, if representable.
pub fn epoch_to_utc(epoch: i64) -> Option<DateTime<Utc>> {
    DateTime::<Utc>::from_timestamp(epoch, 0)
}
