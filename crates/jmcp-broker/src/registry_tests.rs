//! Deterministic, offline tests for the [`crate::ToolBroker`] discovery
//! registry.
//!
//! A [`FakeRuntime`] returns a fixed catalog and a fixed health, so aggregation,
//! dedup, deterministic ordering, and kind routing are exercised with no real
//! provider.

use crate::{
    BrokerError, DiscoveredTool, McpCall, Result, RuntimeHealth, RuntimeOutcome, ToolBroker,
    ToolRuntime,
};
use async_trait::async_trait;
use serde_json::json;

/// A runtime that reports a fixed kind and a fixed discovery catalog, and can be
/// configured to fail discovery to prove fail-closed aggregation.
struct FakeRuntime {
    kind: String,
    tools: Vec<DiscoveredTool>,
    fail: bool,
}

impl FakeRuntime {
    fn new(kind: &str, names: &[&str]) -> Self {
        let tools = names
            .iter()
            .map(|name| DiscoveredTool {
                name: (*name).to_owned(),
                description: format!("{name} from {kind}"),
                input_schema: json!({ "type": "object" }),
                read_only: true,
            })
            .collect();
        Self {
            kind: kind.to_owned(),
            tools,
            fail: false,
        }
    }

    fn failing(kind: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            tools: Vec::new(),
            fail: true,
        }
    }
}

#[async_trait]
impl ToolRuntime for FakeRuntime {
    fn kind(&self) -> &str {
        &self.kind
    }

    async fn discover(&self) -> Result<Vec<DiscoveredTool>> {
        if self.fail {
            return Err(BrokerError::RuntimeNotRegistered(format!(
                "{} discovery is wired to fail",
                self.kind
            )));
        }
        Ok(self.tools.clone())
    }

    async fn health(&self) -> Result<RuntimeHealth> {
        Ok(RuntimeHealth {
            reachable: true,
            kind: self.kind.clone(),
            detail: format!("{} is up", self.kind),
        })
    }

    async fn dry_run(&self, _call: McpCall) -> Result<RuntimeOutcome> {
        Ok(RuntimeOutcome {
            output: json!({}),
            evidence: Vec::new(),
            redacted: false,
            diagnostic_class: None,
        })
    }

    async fn invoke(&self, _call: McpCall) -> Result<RuntimeOutcome> {
        self.dry_run(_call).await
    }
}

#[tokio::test]
async fn discover_all_aggregates_and_tags_by_kind() {
    let broker = ToolBroker::new()
        .register(Box::new(FakeRuntime::new("mcp", &["jeryu.snapshot"])))
        .register(Box::new(FakeRuntime::new("cli", &["jankurai"])));

    let catalog = broker.discover_all().await.expect("aggregation succeeds");
    assert_eq!(catalog.len(), 2);

    // Sorted by (kind, name): cli before mcp.
    assert_eq!(catalog[0].kind, "cli");
    assert_eq!(catalog[0].tool.name, "jankurai");
    assert_eq!(catalog[1].kind, "mcp");
    assert_eq!(catalog[1].tool.name, "jeryu.snapshot");
}

#[tokio::test]
async fn discover_all_dedups_same_kind_and_name() {
    let broker =
        ToolBroker::new().register(Box::new(FakeRuntime::new("cli", &["dup", "dup", "unique"])));

    let catalog = broker.discover_all().await.expect("aggregation succeeds");
    let names: Vec<&str> = catalog.iter().map(|e| e.tool.name.as_str()).collect();
    assert_eq!(names, vec!["dup", "unique"]);
}

#[tokio::test]
async fn same_name_across_kinds_is_kept_distinct() {
    let broker = ToolBroker::new()
        .register(Box::new(FakeRuntime::new("mcp", &["shared"])))
        .register(Box::new(FakeRuntime::new("cli", &["shared"])));

    let catalog = broker.discover_all().await.expect("aggregation succeeds");
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[0].kind, "cli");
    assert_eq!(catalog[1].kind, "mcp");
}

#[tokio::test]
async fn route_returns_the_registered_runtime() {
    let broker = ToolBroker::new()
        .register(Box::new(FakeRuntime::new("mcp", &["a"])))
        .register(Box::new(FakeRuntime::new("cli", &["b"])));

    let cli = broker.route("cli").expect("cli is registered");
    assert_eq!(cli.kind(), "cli");
    let health = cli.health().await.expect("health succeeds");
    assert_eq!(health.kind, "cli");
}

#[tokio::test]
async fn route_unknown_kind_fails_closed() {
    let broker = ToolBroker::new().register(Box::new(FakeRuntime::new("mcp", &["a"])));

    // `&dyn ToolRuntime` is not `Debug`, so match the result directly rather
    // than relying on `expect_err`.
    match broker.route("does-not-exist") {
        Err(BrokerError::RuntimeNotRegistered(kind)) => assert_eq!(kind, "does-not-exist"),
        Err(other) => panic!("expected RuntimeNotRegistered, got {other:?}"),
        Ok(_) => panic!("an unknown kind must fail closed"),
    }
}

#[tokio::test]
async fn discover_all_fails_closed_when_a_runtime_errors() {
    let broker = ToolBroker::new()
        .register(Box::new(FakeRuntime::new("mcp", &["a"])))
        .register(Box::new(FakeRuntime::failing("cli")));

    let err = broker
        .discover_all()
        .await
        .expect_err("a runtime discovery error must fail the aggregation");
    assert!(matches!(err, BrokerError::RuntimeNotRegistered(_)));
}

#[tokio::test]
async fn kinds_lists_registration_order() {
    let broker = ToolBroker::new()
        .register(Box::new(FakeRuntime::new("mcp", &[])))
        .register(Box::new(FakeRuntime::new("cli", &[])));
    assert_eq!(broker.kinds(), vec!["mcp", "cli"]);
}
