//! The warm "fingertips" snapshot: every domain's top items, pre-ranked, behind an
//! `ArcSwap` so reads are lock-free and sub-millisecond — the capsule and
//! `/intel/digest` consume it off the request path. Recompute runs async from a
//! background loop (sources may be network-bound), unlike the synchronous
//! [`jmcp_now::projection::NowProjection`], but the load/store shape is the same.

use std::collections::BTreeMap;
use std::sync::Arc;

use arc_swap::ArcSwap;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::item::{IntelItem, IntelSourceDescriptor};
use crate::query::Lens;
use crate::registry::{IntelContext, IntelRegistry};

/// How many items per domain to keep warm in the snapshot.
const PER_DOMAIN: usize = 8;
/// How many cross-domain priorities to surface in the digest / capsule.
const TOP_PRIORITIES: usize = 8;

/// A domain that failed to produce real data this cycle (backend down, file missing).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DegradedDomain {
    pub domain: String,
    pub reason: String,
}

/// The whole pre-ranked fingertips snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FabricSnapshot {
    /// Event watermark at build time (== `AppState::event_watermark`); lets callers
    /// detect staleness, mirroring `CachedNow::generation`.
    pub generation: i64,
    pub captured_at: DateTime<Utc>,
    /// Top items per subject.
    pub domains: BTreeMap<String, Vec<IntelItem>>,
    /// Subject x lens catalog, for `/intel/catalog` and the capsule.
    pub catalog: Vec<IntelSourceDescriptor>,
    /// The cross-domain pre-ranked priorities (the capsule's "what matters now").
    pub top_priorities: Vec<IntelItem>,
    /// Domains that degraded this cycle.
    pub degraded: Vec<DegradedDomain>,
}

impl FabricSnapshot {
    /// The cold snapshot used before the first recompute lands.
    pub fn empty(captured_at: DateTime<Utc>) -> Self {
        Self {
            generation: -1,
            captured_at,
            domains: BTreeMap::new(),
            catalog: Vec::new(),
            top_priorities: Vec::new(),
            degraded: Vec::new(),
        }
    }

    /// Build a snapshot from all sources. Pure (no cache mutation) so it serves
    /// both the warm recompute loop and on-demand `/intel/digest` requests.
    pub async fn build(
        registry: &IntelRegistry,
        ctx: &IntelContext,
        generation: i64,
    ) -> FabricSnapshot {
        let domains = registry.produce_all(ctx, Lens::Attention, PER_DOMAIN).await;
        let degraded = collect_degraded(&domains);
        let top_priorities = collect_top_priorities(&domains, TOP_PRIORITIES);
        FabricSnapshot {
            generation,
            captured_at: ctx.now,
            domains,
            catalog: registry.descriptors(),
            top_priorities,
            degraded,
        }
    }
}

/// `ArcSwap`-backed holder of the latest [`FabricSnapshot`].
pub struct FabricFingertips {
    registry: Arc<IntelRegistry>,
    cache: ArcSwap<FabricSnapshot>,
}

impl FabricFingertips {
    pub fn new(registry: Arc<IntelRegistry>, now: DateTime<Utc>) -> Self {
        Self {
            registry,
            cache: ArcSwap::from_pointee(FabricSnapshot::empty(now)),
        }
    }

    /// Lock-free read of the current snapshot.
    pub fn load(&self) -> Arc<FabricSnapshot> {
        self.cache.load_full()
    }

    pub fn registry(&self) -> &IntelRegistry {
        &self.registry
    }

    /// Build a fresh snapshot from all sources and swap it in. Returns the new
    /// snapshot. Intended to be called from a background loop with a fresh
    /// [`IntelContext`] and the current event watermark.
    pub async fn recompute(&self, ctx: &IntelContext, generation: i64) -> Arc<FabricSnapshot> {
        let snapshot = FabricSnapshot::build(&self.registry, ctx, generation).await;
        let arc = Arc::new(snapshot);
        self.cache.store(arc.clone());
        arc
    }
}

/// A degraded item is marked by `card.kind == "degraded"`.
fn collect_degraded(domains: &BTreeMap<String, Vec<IntelItem>>) -> Vec<DegradedDomain> {
    let mut degraded = Vec::new();
    for items in domains.values() {
        for item in items {
            if item.card.kind == "degraded" {
                degraded.push(DegradedDomain {
                    domain: item.domain.clone(),
                    reason: item.headline.clone(),
                });
            }
        }
    }
    degraded
}

/// Flatten all real (non-degraded) items and take the highest-scoring `n`.
fn collect_top_priorities(domains: &BTreeMap<String, Vec<IntelItem>>, n: usize) -> Vec<IntelItem> {
    let mut all: Vec<IntelItem> = domains
        .values()
        .flatten()
        .filter(|item| item.card.kind != "degraded")
        .cloned()
        .collect();
    all.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    all.truncate(n);
    all
}
