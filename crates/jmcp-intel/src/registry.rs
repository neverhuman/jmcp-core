//! The [`IntelSource`] trait and the registry that fans a query out to one source
//! (or every source, for snapshot fill). Registration is a builder chain, mirroring
//! `jmcp_broker::ToolBroker` — adding a domain is one `.register(...)` line.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use jmcp_app::AppState;

use crate::item::{IntelItem, IntelSourceDescriptor};
use crate::query::{IntelQuery, Lens, Scope};

/// Read-only handle the sources fan out from. Cheap to build (an `AppState` clone
/// is `Arc`-based) so the recompute loop can mint a fresh one per tick.
#[derive(Clone)]
pub struct IntelContext {
    pub state: AppState,
    pub now: DateTime<Utc>,
}

impl IntelContext {
    pub fn new(state: AppState, now: DateTime<Utc>) -> Self {
        Self { state, now }
    }
}

/// A registered intel domain. `produce` MUST NOT error — an unreachable backend
/// returns a single degraded marker item (see [`crate::sources::degraded_item`]),
/// never a `Result`, so one dead source never blocks the snapshot.
#[async_trait]
pub trait IntelSource: Send + Sync {
    /// Wire subject id (the `{subject}` in `/intel/{subject}`). Unique in a registry.
    fn domain(&self) -> &str;
    /// Self-description for the catalog / capsule.
    fn descriptor(&self) -> IntelSourceDescriptor;
    /// Produce ranked items for this query (unsorted; the registry sorts + caps).
    async fn produce(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem>;
}

/// A fail-closed collection of sources.
#[derive(Default)]
pub struct IntelRegistry {
    sources: Vec<Box<dyn IntelSource>>,
}

impl IntelRegistry {
    /// Register a source (builder style).
    pub fn register(mut self, source: Box<dyn IntelSource>) -> Self {
        self.sources.push(source);
        self
    }

    /// All source descriptors, for the catalog / capsule.
    pub fn descriptors(&self) -> Vec<IntelSourceDescriptor> {
        self.sources.iter().map(|source| source.descriptor()).collect()
    }

    /// The registered subject ids.
    pub fn domains(&self) -> Vec<String> {
        self.sources.iter().map(|source| source.domain().to_owned()).collect()
    }

    /// Look up one source by domain id.
    pub fn get(&self, domain: &str) -> Option<&dyn IntelSource> {
        self.sources
            .iter()
            .find(|source| source.domain() == domain)
            .map(|boxed| boxed.as_ref())
    }

    /// Run a single query: route to its source, sort by score desc (id asc tiebreak),
    /// cap to `limit`. Unknown subject yields an empty result (fail-closed).
    pub async fn query(&self, ctx: &IntelContext, query: &IntelQuery) -> Vec<IntelItem> {
        let Some(source) = self.get(&query.subject) else {
            return Vec::new();
        };
        let mut items = source.produce(ctx, query).await;
        sort_items(&mut items);
        items.truncate(query.limit.max(1));
        items
    }

    /// Produce every domain's top items for the snapshot. Awaited sequentially —
    /// P1 sources read local files / in-process state and complete instantly;
    /// concurrency arrives with the first real network-bound source.
    pub async fn produce_all(
        &self,
        ctx: &IntelContext,
        lens: Lens,
        per_domain: usize,
    ) -> BTreeMap<String, Vec<IntelItem>> {
        let mut out = BTreeMap::new();
        for source in &self.sources {
            let query = IntelQuery {
                subject: source.domain().to_owned(),
                lens: Some(lens),
                scope: Scope::Global,
                limit: per_domain,
                relevance: None,
            };
            let mut items = source.produce(ctx, &query).await;
            sort_items(&mut items);
            items.truncate(per_domain.max(1));
            out.insert(source.domain().to_owned(), items);
        }
        out
    }
}

fn sort_items(items: &mut [IntelItem]) {
    items.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
}

/// The wired default registry. Adding a domain = one line here.
pub fn default_registry() -> IntelRegistry {
    use crate::sources;
    IntelRegistry::default()
        .register(Box::new(sources::repos::ReposSource))
        .register(Box::new(sources::agents::AgentsSource))
        .register(Box::new(sources::agents::JekkoRunsSource))
        .register(Box::new(sources::agents::JailgunRunsSource))
        .register(Box::new(sources::ci_bottlenecks::CiBottlenecksSource))
        .register(Box::new(sources::duplication::DuplicationSource))
        .register(Box::new(sources::tool_gaps::ToolGapsSource))
}
