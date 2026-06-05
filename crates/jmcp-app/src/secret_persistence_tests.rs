//! Secret-property coverage for persisted AppState surfaces.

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

const SENTINEL_SECRET: &str = "SENTINEL-SECRET-abc123";
const SENTINEL_BEARER: &str = "Bearer SENTINEL-SECRET-abc123";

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

    fn last_call(&self) -> Option<McpCall> {
        self.last_call.lock().expect("last_call lock").clone()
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

fn secret_echoing_outcome() -> RuntimeOutcome {
    RuntimeOutcome {
        output: json!({
            "host": "loopback",
            "echoedAuthorization": SENTINEL_BEARER,
            "rawToken": SENTINEL_SECRET,
            "reflectedOutput": format!("upstream reflected {SENTINEL_BEARER}"),
            "headers": {
                "authorization": SENTINEL_BEARER,
                "cookie": format!("jmcp_session={SENTINEL_SECRET}"),
                "x_api_key": SENTINEL_SECRET,
            },
            "nested": [
                {
                    "auth": SENTINEL_BEARER,
                    "profile": {
                        "apiKey": SENTINEL_SECRET,
                        "password": SENTINEL_SECRET,
                    }
                },
                {
                    "message": format!("authorization: {SENTINEL_BEARER}"),
                    "setCookie": format!("jmcp={SENTINEL_SECRET}"),
                }
            ],
            "deep": {
                "tokens": {
                    "refresh_token": SENTINEL_SECRET,
                    "bearerEcho": format!("Bearer {SENTINEL_SECRET}"),
                },
            },
        }),
        evidence: vec![Evidence {
            kind: "mcp.tools_call".to_owned(),
            uri: format!("mcp://jeryu-mcp/jeryu.get_system_snapshot?token={SENTINEL_SECRET}"),
            captured_at: Utc::now(),
        }],
        redacted: false,
        diagnostic_class: None,
    }
}

fn clean_outcome() -> RuntimeOutcome {
    RuntimeOutcome {
        output: json!({ "host": "loopback", "load": 0.5 }),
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
        reason: Some("secret-property proof".to_owned()),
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

fn assert_no_sentinel(surface: &str, context: &str) {
    assert!(
        !surface.contains(SENTINEL_SECRET),
        "{context}: raw sentinel secret leaked into a persisted record: {surface}"
    );
    assert!(
        !surface.contains(SENTINEL_BEARER),
        "{context}: bearer-like sentinel leaked into a persisted record: {surface}"
    );
}

#[test]
fn clean_runtime_persists_observation_without_any_secret() {
    // Pin the shared bearer env stable for the broker call so a redaction-suite
    // mutation can never race the token resolution inside `call_tool`.
    let _guard = BearerEnvGuard::hold();
    let runtime = CannedRuntime::new(clean_outcome());
    let state = test_state().with_runtime(runtime.clone());

    let observation = state
        .call_tool("jeryu.system.snapshot", snapshot_request())
        .expect("governed call returns an observation");

    assert_eq!(runtime.invocation_count(), 1);
    assert_eq!(observation.output["result"]["host"], "loopback");
    let persisted = state.tool_calls().expect("tool_calls");
    assert_eq!(
        persisted["observations"]
            .as_array()
            .expect("observations array")
            .len(),
        1
    );

    let surface = dump_store_surface(&state);
    assert_no_sentinel(&surface, "clean runtime");
}

#[test]
fn runtime_call_arguments_never_carry_a_bearer() {
    let _guard = BearerEnvGuard::hold();
    let runtime = CannedRuntime::new(clean_outcome());
    let state = test_state().with_runtime(runtime.clone());

    state
        .call_tool("jeryu.system.snapshot", snapshot_request())
        .expect("governed call returns an observation");

    let call = runtime.last_call().expect("runtime reached");
    assert_eq!(call.tool, "jeryu.get_system_snapshot");
    let arguments = serde_json::to_string(&call.arguments).expect("arguments serialize");
    assert!(
        !arguments.contains(SENTINEL_SECRET) && !arguments.contains(SENTINEL_BEARER),
        "runtime call arguments must never carry a bearer/secret: {arguments}"
    );

    let persisted = state.tool_calls().expect("tool_calls");
    let plan_input = serde_json::to_string(&persisted["plans"]).expect("plan surface serializes");
    assert!(
        !plan_input.contains(SENTINEL_SECRET) && !plan_input.contains(SENTINEL_BEARER),
        "persisted plan input must never carry a bearer/secret: {plan_input}"
    );
}

#[test]
fn reflected_bearer_must_not_land_in_any_persisted_record() {
    let _guard = BearerEnvGuard::hold();
    let runtime = CannedRuntime::new(secret_echoing_outcome());
    let state = test_state().with_runtime(runtime.clone());

    state
        .call_tool("jeryu.system.snapshot", snapshot_request())
        .expect("governed call returns an observation");
    assert_eq!(runtime.invocation_count(), 1);

    let persisted = state.tool_calls().expect("tool_calls");
    let observation = &persisted["observations"].as_array().unwrap()[0];
    assert_eq!(observation["redacted"], true);
    assert_eq!(
        observation["output"]["result"]["headers"]["authorization"],
        "[REDACTED]"
    );
    assert_eq!(
        observation["output"]["result"]["nested"][0]["profile"]["password"],
        "[REDACTED]"
    );
    assert_eq!(observation["evidence"][1]["uri"], "redacted://secret");

    let surface = dump_store_surface(&state);
    assert_no_sentinel(&surface, "reflected bearer from misbehaving upstream");
}
