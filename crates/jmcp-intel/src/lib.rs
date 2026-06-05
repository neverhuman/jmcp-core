//! Pre-scored, pre-ranked system "intel" for the JARVIS voice brain and cockpit.
//!
//! The voice assistant needs an instant, generalizable sense of *what matters right
//! now* — repos needing attention, live agents, CI bottlenecks, code duplication,
//! tool gaps, and (over time) anything else. Rather than hard-code one query per
//! concern, every concern is a registered [`IntelSource`] that, given an
//! [`IntelQuery`] (`subject` + [`Lens`] + [`Scope`]), returns a ranked `Vec` of
//! [`IntelItem`]s. Adding a concern is one source impl + one `.register()` line.
//!
//! A background loop folds all sources into a warm [`FabricSnapshot`] held behind an
//! `ArcSwap` ([`FabricFingertips`]), so the capsule and `/intel/digest` read it in
//! sub-millisecond time off the request path — the same shape as
//! [`jmcp_now::projection::NowProjection`].
//!
//! Scoring reuses the deck ranker's weighted-factor model
//! ([`jmcp_now::ranking::normalized`]) so intel and the Mission Deck agree on what
//! "high priority" means.

mod global;
mod item;
mod query;
mod registry;
mod scoring;
mod snapshot;
mod sources;

pub use global::{fingertips, refresh, warm_snapshot};
pub use item::{IntelAction, IntelCard, IntelItem, IntelMetric, IntelSourceDescriptor};
pub use query::{IntelQuery, Lens, Scope};
pub use registry::{default_registry, IntelContext, IntelRegistry, IntelSource};
pub use scoring::{weighted_intel_score, WeightedFactor};
pub use snapshot::{DegradedDomain, FabricFingertips, FabricSnapshot};
pub use sources::degraded_item;

#[cfg(test)]
mod tests;
