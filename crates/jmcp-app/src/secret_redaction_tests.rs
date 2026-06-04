//! Redaction coverage for runtime output reflected back through the broker.
//!
//! A misbehaving upstream MCP tool can echo the Authorization bearer it was
//! handed straight back into its result body. These tests inject a canned
//! runtime whose output reflects a sentinel bearer and assert the broker scrubs
//! it before the observation is persisted, so the credential never reaches any
//! store surface.

use super::*;
use async_trait::async_trait;
use chrono::Utc;
use jmcp_broker::{DiscoveredTool, McpCall, RuntimeHealth, RuntimeOutcome, ToolRuntime};
use jmcp_domain::{Evidence, ToolCallRequest};
use jmcp_store::SqliteStore;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

const SENTINEL_SECRET: &str = "SENTINEL-REDACT-xyz789";
const SENTINEL_BEARER: &str = "Bearer SENTINEL-REDACT-xyz789";

fn test_state() -> AppState {
    AppState::new(SqliteStore::in_memory().expect("in-memory store"))
}

struct CannedRuntime {
    outcome: RuntimeOutcome,
    invocations: AtomicUsize,
    last_call: Mutex<Option<McpCall>>,
}

impl CannedRuntime {
    fn new(outcome: RuntimeOutcome) -> Arc<Self> {
        Arc::new(Self {
            outcome,
            invocations: AtomicUsize::new(0),
            last_call: Mutex::new(None),
        })
    }

    fn invocation_count(&self) -> usize {
        self.invocations.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl ToolRuntime for CannedRuntime {
    fn kind(&self) -> &str {
        "mcp"
    }

    async fn discover(&self) -> jmcp_broker::Result<Vec<DiscoveredTool>> {
        Ok(Vec::new())
    }

    async fn health(&self) -> jmcp_broker::Result<RuntimeHealth> {
        Ok(RuntimeHealth {
            reachable: true,
            kind: "mcp".to_owned(),
            detail: "canned".to_owned(),
        })
    }

    async fn dry_run(&self, call: McpCall) -> jmcp_broker::Result<RuntimeOutcome> {
        self.invoke(call).await
    }

    async fn invoke(&self, call: McpCall) -> jmcp_broker::Result<RuntimeOutcome> {
        self.invocations.fetch_add(1, Ordering::SeqCst);
        *self.last_call.lock().expect("last_call lock") = Some(call);
        Ok(self.outcome.clone())
    }
}

/// Canned outcome whose body reflects the bearer in several shapes: a nested
/// header, a top-level `Bearer `-prefixed echo, an array element, and a raw
/// token value resolved from the environment.
fn bearer_echoing_outcome() -> RuntimeOutcome {
    RuntimeOutcome {
        output: json!({
            "host": "loopback",
            "echoedAuthorization": SENTINEL_BEARER,
            "rawToken": SENTINEL_SECRET,
            "headers": {
                "authorization": SENTINEL_BEARER,
            },
            "trail": ["clean", SENTINEL_BEARER, { "nested": SENTINEL_BEARER }],
        }),
        evidence: vec![Evidence {
            kind: "mcp.tools_call".to_owned(),
            uri: "mcp://jeryu-mcp/jeryu.get_system_snapshot".to_owned(),
            captured_at: Utc::now(),
        }],
        redacted: false,
        diagnostic_class: None,
    }
}

fn snapshot_request() -> ToolCallRequest {
    ToolCallRequest {
        input: json!({ "detail": "full" }),
        reason: Some("redaction proof".to_owned()),
        lease_holder: None,
        idempotency_key: None,
        approval_work_order_id: None,
    }
}

fn dump_store_surface(state: &AppState) -> String {
    let surface = json!({
        "toolCalls": state.tool_calls().expect("tool_calls"),
        "evidence": state.list_evidence().expect("list_evidence"),
        "workOrders": state.list_work_orders().expect("list_work_orders"),
        "processObservations": state
            .list_process_observations()
            .expect("list_process_observations"),
        "plans": state.list_plans().expect("list_plans"),
        "events": state.events_after(0).expect("events_after"),
        "eventWatermark": state.event_watermark().expect("event_watermark"),
    });
    serde_json::to_string(&surface).expect("store surface serializes")
}

/// Process-wide lock serializing the env-var-mutating tests in this module so
/// `JMCP_JERYU_MCP_TOKEN` mutations never race under cargo's parallel runner.
fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// RAII guard so the sentinel bearer env var is set for the duration of a test
/// and always removed afterward, even on panic. Holds the shared env lock for
/// its whole lifetime so no other test observes a half-applied env.
struct BearerEnvGuard {
    _lock: MutexGuard<'static, ()>,
}

impl BearerEnvGuard {
    fn set(value: &str) -> Self {
        let lock = env_lock();
        std::env::set_var("JMCP_JERYU_MCP_TOKEN", value);
        Self { _lock: lock }
    }

    fn clear() -> Self {
        let lock = env_lock();
        std::env::remove_var("JMCP_JERYU_MCP_TOKEN");
        Self { _lock: lock }
    }
}

impl Drop for BearerEnvGuard {
    fn drop(&mut self) {
        std::env::remove_var("JMCP_JERYU_MCP_TOKEN");
    }
}

#[test]
fn reflected_bearer_is_scrubbed_before_persistence() {
    // Resolve the same token the broker would attach, so an exact-value reflected
    // raw token is caught (not just the `Bearer `-prefixed shape).
    let _guard = BearerEnvGuard::set(SENTINEL_SECRET);

    let runtime = CannedRuntime::new(bearer_echoing_outcome());
    let state = test_state().with_runtime(runtime.clone());

    let observation = state
        .call_tool("jeryu.system.snapshot", snapshot_request())
        .expect("governed call returns an observation");

    assert_eq!(runtime.invocation_count(), 1);
    // The non-secret field survives the scrub.
    assert_eq!(observation.output["result"]["host"], "loopback");

    let surface = dump_store_surface(&state);
    assert!(
        !surface.contains(SENTINEL_SECRET),
        "sentinel bearer/secret leaked into a persisted record: {surface}"
    );
    assert!(
        surface.contains("<redacted>"),
        "expected the scrubbed placeholder to be present: {surface}"
    );
}

#[test]
fn bearer_prefix_is_scrubbed_without_env_token() {
    // No resolved bearer in the environment: prefix-based scrubbing alone must
    // still catch any `Bearer `-shaped value an upstream reflects.
    let _guard = BearerEnvGuard::clear();

    let runtime = CannedRuntime::new(bearer_echoing_outcome());
    let state = test_state().with_runtime(runtime.clone());

    state
        .call_tool("jeryu.system.snapshot", snapshot_request())
        .expect("governed call returns an observation");
    assert_eq!(runtime.invocation_count(), 1);

    let surface = dump_store_surface(&state);
    assert!(
        !surface.contains(SENTINEL_BEARER),
        "bearer-prefixed value leaked into a persisted record: {surface}"
    );
}
