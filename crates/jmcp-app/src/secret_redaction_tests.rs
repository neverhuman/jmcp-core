//! Redaction coverage for runtime output reflected back through the broker.
//!
//! A misbehaving upstream MCP tool can echo the Authorization bearer it was
//! handed straight back into its result body. These tests inject a canned
//! runtime whose output reflects a sentinel bearer and assert the broker scrubs
//! it before the observation is persisted, so the credential never reaches any
//! store surface.

use super::secret_env_test_support::BearerEnvGuard;
use super::*;
use async_trait::async_trait;
use chrono::Utc;
use jmcp_broker::{DiscoveredTool, McpCall, RuntimeHealth, RuntimeOutcome, ToolRuntime};
use jmcp_domain::{Evidence, ToolCallRequest};
use jmcp_store::SqliteStore;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const SENTINEL_SECRET: &str = "SENTINEL-REDACT-xyz789";
const SENTINEL_BEARER: &str = "Bearer SENTINEL-REDACT-xyz789";
/// A raw, token-shaped credential carried under a *non*-secret-named key and with
/// no `Bearer ` / `token=` text marker. The key/text redaction layer has nothing
/// to grab onto, so this value is scrubbed *only* by the broker's exact-bearer
/// match once the env token resolves to it. It is the canary that proves the
/// broker scrub itself ran — remove `scrub_runtime_output` and this leaks.
const SENTINEL_RAW_TOKEN: &str = "SENTINEL-RAW-abcdef0123456789xyz";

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

/// Canned outcome that hides a raw, token-shaped credential under a non-secret
/// key inside an array. Nothing in the key/text redaction layer matches it, so it
/// survives unless the broker's exact-bearer scrub catches it. The env token must
/// be set to [`SENTINEL_RAW_TOKEN`] for the broker to recognize it.
fn broker_only_canary_outcome() -> RuntimeOutcome {
    RuntimeOutcome {
        output: json!({
            "host": "loopback",
            // `nodes` is not a secret-named key and the value carries no text
            // marker, so only the broker exact-match scrub can redact it.
            "nodes": ["alpha", SENTINEL_RAW_TOKEN, "omega"],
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
    // No resolved bearer in the environment: shape-based scrubbing alone must
    // still catch any `Bearer <token>`-shaped value an upstream reflects.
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
    // The broker scrub writes its own marker. If `scrub_runtime_output` were
    // reverted, the reflected `Bearer ...` values would instead be caught by the
    // downstream key/text layer's `[REDACTED]`, so the broker-owned marker would
    // be absent. Asserting it pins the scrub to the broker, not the fallback.
    assert!(
        surface.contains("<redacted>"),
        "expected the broker-owned scrub marker to be present: {surface}"
    );
}

#[test]
fn broker_scrub_catches_value_the_key_text_layer_cannot() {
    // Resolve the env token to a raw, token-shaped credential, then reflect it
    // under a non-secret key with no text marker. The key/text redaction layer
    // has nothing to match, so the value survives unless the broker's exact
    // scrub runs. This test FAILS (the raw token leaks) if `scrub_runtime_output`
    // is removed, proving the broker layer is load-bearing.
    let _guard = BearerEnvGuard::set(SENTINEL_RAW_TOKEN);

    let runtime = CannedRuntime::new(broker_only_canary_outcome());
    let state = test_state().with_runtime(runtime.clone());

    let observation = state
        .call_tool("jeryu.system.snapshot", snapshot_request())
        .expect("governed call returns an observation");
    assert_eq!(runtime.invocation_count(), 1);
    // The benign array siblings survive untouched.
    assert_eq!(observation.output["result"]["nodes"][0], "alpha");
    assert_eq!(observation.output["result"]["nodes"][2], "omega");

    let surface = dump_store_surface(&state);
    assert!(
        !surface.contains(SENTINEL_RAW_TOKEN),
        "raw token only the broker scrub catches leaked into a record: {surface}"
    );
    assert!(
        surface.contains("<redacted>"),
        "expected the broker-owned scrub marker on the canary value: {surface}"
    );
}
