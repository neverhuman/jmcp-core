//! Deterministic, offline broker tests.
//!
//! A [`CannedTransport`] returns scripted JSON-RPC responses and records the
//! requests it received, so the wire mapping and request construction are
//! exercised with no real network — mirroring the injectable-client testability
//! used in `jmcp-adapter-jekko/src/worker_run.rs`.

use crate::mcp::{McpEndpoint, McpRuntime, McpTransport, TransportRequest, TransportResponse};
use crate::{BrokerError, McpCall, ToolRuntime};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// A transport that answers each `send` with the next scripted response and
/// records every request it was handed.
struct CannedTransport {
    responses: Mutex<std::collections::VecDeque<TransportResponse>>,
    requests: Mutex<Vec<TransportRequest>>,
}

impl CannedTransport {
    fn new(responses: Vec<TransportResponse>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into_iter().collect()),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn last_request(&self) -> TransportRequest {
        self.requests
            .lock()
            .expect("requests lock")
            .last()
            .cloned()
            .expect("at least one request recorded")
    }

    fn request_count(&self) -> usize {
        self.requests.lock().expect("requests lock").len()
    }
}

#[async_trait]
impl McpTransport for CannedTransport {
    async fn send(&self, request: TransportRequest) -> crate::Result<TransportResponse> {
        self.requests.lock().expect("requests lock").push(request);
        let next = self
            .responses
            .lock()
            .expect("responses lock")
            .pop_front()
            .expect("a scripted response for every send");
        Ok(next)
    }
}

/// Build a 200 OK JSON response with no extra headers.
fn ok_json(body: Value) -> TransportResponse {
    TransportResponse {
        status: 200,
        headers: BTreeMap::new(),
        body: body.to_string(),
    }
}

/// Build a 200 OK initialize response that mints a session id header.
fn ok_initialize(session_id: &str) -> TransportResponse {
    let mut headers = BTreeMap::new();
    headers.insert("mcp-session-id".to_owned(), session_id.to_owned());
    headers.insert("mcp-protocol-version".to_owned(), "2025-11-25".to_owned());
    TransportResponse {
        status: 200,
        headers,
        body: json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "protocolVersion": "2025-11-25",
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "jeryu", "version": "x" }
            }
        })
        .to_string(),
    }
}

fn sessionless_endpoint() -> McpEndpoint {
    McpEndpoint {
        name: "jnoccio-router".to_owned(),
        url: "http://127.0.0.1:8765".to_owned(),
        requires_session: false,
        protocol_version: "2025-06-18".to_owned(),
        bearer_env: None,
    }
}

fn session_endpoint() -> McpEndpoint {
    McpEndpoint {
        name: "jeryu-forge".to_owned(),
        url: "http://127.0.0.1:18877/".to_owned(),
        requires_session: true,
        protocol_version: "2025-11-25".to_owned(),
        bearer_env: None,
    }
}

#[tokio::test]
async fn tools_list_parses_into_discovered_tools() {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "result": {
            "tools": [
                {
                    "name": "jeryu.fetch_capsule",
                    "title": "Fetch capsule",
                    "description": "Fetch the latest structured failure capsule.",
                    "inputSchema": { "type": "object", "properties": { "job": { "type": "string" } }, "required": ["job"] },
                    "annotations": { "readOnlyHint": true, "destructiveHint": false }
                },
                {
                    "name": "jeryu.request_merge",
                    "description": "Request a merge.",
                    "inputSchema": { "type": "object" },
                    "annotations": { "readOnlyHint": false }
                }
            ]
        }
    });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let tools = runtime.discover().await.expect("discover succeeds");
    assert_eq!(tools.len(), 2);

    assert_eq!(tools[0].name, "jeryu.fetch_capsule");
    assert_eq!(
        tools[0].description,
        "Fetch the latest structured failure capsule."
    );
    assert!(tools[0].read_only);
    assert_eq!(
        tools[0].input_schema["properties"]["job"]["type"],
        json!("string")
    );

    assert_eq!(tools[1].name, "jeryu.request_merge");
    assert!(!tools[1].read_only);
}

#[tokio::test]
async fn tools_call_parses_structured_content_into_outcome() {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "result": {
            "content": [{ "type": "text", "text": "system snapshot" }],
            "structuredContent": {
                "success": true,
                "message": "system snapshot",
                "data": { "engine_ready": true, "open_prs": 0 }
            },
            "isError": false
        }
    });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let outcome = runtime
        .invoke(McpCall::new("jeryu.get_system_snapshot", json!({})))
        .await
        .expect("invoke succeeds");

    assert_eq!(
        outcome.output,
        json!({ "engine_ready": true, "open_prs": 0 })
    );
    assert!(!outcome.redacted);
    assert!(outcome.diagnostic_class.is_none());
    assert_eq!(outcome.evidence.len(), 1);
    assert_eq!(outcome.evidence[0].kind, "mcp.tools_call");
    assert_eq!(
        outcome.evidence[0].uri,
        "mcp://jnoccio-router/jeryu.get_system_snapshot"
    );
}

#[tokio::test]
async fn tool_level_failure_sets_diagnostic_class_without_panic() {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "result": {
            "content": [{ "type": "text", "text": "merge blocked" }],
            "structuredContent": {
                "success": false,
                "message": "merge blocked: failing checks",
                "data": null
            },
            "isError": true
        }
    });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let outcome = runtime
        .dry_run(McpCall::new("jeryu.request_merge", json!({ "id": 1 })))
        .await
        .expect("dry_run returns an outcome, not an error, for tool-level failure");

    assert_eq!(
        outcome.diagnostic_class.as_deref(),
        Some("merge blocked: failing checks")
    );
    assert_eq!(outcome.output, Value::Null);
}

#[tokio::test]
async fn json_rpc_error_maps_to_typed_error() {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "error": { "code": -32601, "message": "method not found" }
    });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let err = runtime
        .invoke(McpCall::new("jeryu.unknown", json!({})))
        .await
        .expect_err("a JSON-RPC error must surface as a typed error");

    match err {
        BrokerError::JsonRpc {
            endpoint,
            code,
            message,
        } => {
            assert_eq!(endpoint, "jnoccio-router");
            assert_eq!(code, -32601);
            assert_eq!(message, "method not found");
        }
        other => panic!("expected JsonRpc error, got {other:?}"),
    }
}

#[tokio::test]
async fn json_rpc_id_mismatch_fails_closed() {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 99,
        "result": {
            "content": [],
            "structuredContent": { "success": true, "data": {} },
            "isError": false
        }
    });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let err = runtime
        .invoke(McpCall::new("jeryu.get_system_snapshot", json!({})))
        .await
        .expect_err("a stale JSON-RPC response id must fail closed");

    match err {
        BrokerError::IdMismatch {
            endpoint,
            expected,
            got,
        } => {
            assert_eq!(endpoint, "jnoccio-router");
            assert_eq!(expected, "3");
            assert_eq!(got, "99");
        }
        other => panic!("expected IdMismatch, got {other:?}"),
    }
}

#[tokio::test]
async fn non_success_http_status_maps_to_typed_error() {
    let response = TransportResponse {
        status: 404,
        headers: BTreeMap::new(),
        body: "unknown MCP session".to_owned(),
    };
    let transport = CannedTransport::new(vec![response]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let err = runtime.discover().await.expect_err("404 must be an error");
    match err {
        BrokerError::HttpStatus {
            endpoint,
            status,
            body,
        } => {
            assert_eq!(endpoint, "jnoccio-router");
            assert_eq!(status, 404);
            assert_eq!(body, "unknown MCP session");
        }
        other => panic!("expected HttpStatus error, got {other:?}"),
    }
}

#[tokio::test]
async fn sessionless_path_builds_request_without_session_headers() {
    let body = json!({ "jsonrpc": "2.0", "id": 3, "result": { "structuredContent": {} } });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    runtime
        .invoke(McpCall::new("worker_run", json!({ "task": "x" })))
        .await
        .expect("invoke succeeds");

    // Exactly one request: no initialize handshake for the sessionless dialect.
    assert_eq!(transport.request_count(), 1);
    let request = transport.last_request();
    assert_eq!(request.url, "http://127.0.0.1:8765/mcp");
    assert_eq!(
        request.headers.get("Mcp-Method").map(String::as_str),
        Some("tools/call")
    );
    assert!(!request.headers.contains_key("Mcp-Session-Id"));
    assert!(!request.headers.contains_key("MCP-Protocol-Version"));
    assert!(!request.headers.contains_key("Mcp-Name"));
    assert_eq!(request.body["params"]["name"], json!("worker_run"));
    assert_eq!(request.body["params"]["arguments"], json!({ "task": "x" }));
    assert!(request.bearer.is_none());
}

#[tokio::test]
async fn session_path_initializes_then_attaches_session_headers() {
    let call_body = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "result": {
            "structuredContent": { "success": true, "message": "ok", "data": { "n": 1 } },
            "isError": false
        }
    });
    let transport = CannedTransport::new(vec![ok_initialize("sess-abc"), ok_json(call_body)]);
    let runtime = McpRuntime::new(session_endpoint(), transport.clone());

    let outcome = runtime
        .invoke(McpCall::new(
            "jeryu.explain_blockers",
            json!({ "entity_id": 1 }),
        ))
        .await
        .expect("invoke succeeds");
    assert_eq!(outcome.output, json!({ "n": 1 }));

    // Two requests: initialize, then tools/call.
    assert_eq!(transport.request_count(), 2);
    let call_request = transport.last_request();
    assert_eq!(call_request.url, "http://127.0.0.1:18877/mcp");
    assert_eq!(
        call_request
            .headers
            .get("Mcp-Session-Id")
            .map(String::as_str),
        Some("sess-abc")
    );
    assert_eq!(
        call_request
            .headers
            .get("MCP-Protocol-Version")
            .map(String::as_str),
        Some("2025-11-25")
    );
    assert_eq!(
        call_request.headers.get("Mcp-Name").map(String::as_str),
        Some("jeryu.explain_blockers")
    );
    assert_eq!(
        call_request.headers.get("Mcp-Method").map(String::as_str),
        Some("tools/call")
    );
}

#[tokio::test]
async fn session_is_cached_across_calls() {
    let list_body = json!({ "jsonrpc": "2.0", "id": 2, "result": { "tools": [] } });
    let call_body = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "result": { "structuredContent": { "success": true, "message": "ok" }, "isError": false }
    });
    let transport = CannedTransport::new(vec![
        ok_initialize("sess-xyz"),
        ok_json(list_body),
        ok_json(call_body),
    ]);
    let runtime = McpRuntime::new(session_endpoint(), transport.clone());

    runtime.discover().await.expect("discover succeeds");
    runtime
        .invoke(McpCall::new("jeryu.run_tests", json!({})))
        .await
        .expect("invoke succeeds");

    // initialize once, then list + call reuse the cached session: 3 total.
    assert_eq!(transport.request_count(), 3);
}

#[tokio::test]
async fn missing_session_id_header_fails_closed() {
    // An initialize that returns 200 but no session header must fail closed.
    let bad_init = TransportResponse {
        status: 200,
        headers: BTreeMap::new(),
        body: json!({ "jsonrpc": "2.0", "id": 1, "result": {} }).to_string(),
    };
    let transport = CannedTransport::new(vec![bad_init]);
    let runtime = McpRuntime::new(session_endpoint(), transport.clone());

    let err = runtime
        .discover()
        .await
        .expect_err("no session id must be an error");
    match err {
        BrokerError::MissingSessionId { endpoint } => assert_eq!(endpoint, "jeryu-forge"),
        other => panic!("expected MissingSessionId, got {other:?}"),
    }
}

#[tokio::test]
async fn missing_bearer_env_fails_closed() {
    let endpoint = McpEndpoint {
        name: "secured".to_owned(),
        url: "http://127.0.0.1:8765".to_owned(),
        requires_session: false,
        protocol_version: "2025-06-18".to_owned(),
        bearer_env: Some("JMCP_BROKER_TEST_UNSET_TOKEN_VAR".to_owned()),
    };
    let transport = CannedTransport::new(vec![]);
    let runtime = McpRuntime::new(endpoint, transport.clone());

    let err = runtime
        .discover()
        .await
        .expect_err("an unset configured bearer var must fail closed");
    match err {
        BrokerError::MissingBearerToken(var) => assert_eq!(var, "JMCP_BROKER_TEST_UNSET_TOKEN_VAR"),
        other => panic!("expected MissingBearerToken, got {other:?}"),
    }
    // No request was sent because resolution failed before transport use.
    assert_eq!(transport.request_count(), 0);
}

#[tokio::test]
async fn health_reports_reachable_when_list_answers() {
    let body = json!({ "jsonrpc": "2.0", "id": 2, "result": { "tools": [] } });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let health = runtime.health().await.expect("health succeeds");
    assert!(health.reachable);
    assert_eq!(health.kind, "mcp");
    assert!(health.detail.contains("jnoccio-router"));
}

#[tokio::test]
async fn decode_error_on_garbage_body_is_typed() {
    let response = TransportResponse {
        status: 200,
        headers: BTreeMap::new(),
        body: "not json at all".to_owned(),
    };
    let transport = CannedTransport::new(vec![response]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let err = runtime
        .discover()
        .await
        .expect_err("garbage body must be a decode error");
    assert!(matches!(err, BrokerError::Decode { .. }));
}

#[tokio::test]
async fn tools_call_envelope_without_result_or_error_fails_closed() {
    // A 200-OK tools/call envelope that carries neither `result` nor `error`
    // must fail closed as a decode error, never an empty-success outcome.
    let body = json!({ "jsonrpc": "2.0", "id": 3 });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let err = runtime
        .invoke(McpCall::new("jeryu.get_system_snapshot", json!({})))
        .await
        .expect_err("a result-less tools/call envelope must fail closed");
    match err {
        BrokerError::Decode { endpoint, detail } => {
            assert_eq!(endpoint, "jnoccio-router");
            assert!(
                detail.contains("jeryu.get_system_snapshot"),
                "decode detail must name the tool, got {detail:?}"
            );
        }
        other => panic!("expected Decode error, got {other:?}"),
    }
}

#[tokio::test]
async fn tools_list_envelope_without_result_or_error_fails_closed() {
    // A 200-OK tools/list envelope with neither `result` nor `error` must fail
    // closed as a decode error, never an empty tool catalog.
    let body = json!({ "jsonrpc": "2.0", "id": 2 });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let err = runtime
        .discover()
        .await
        .expect_err("a result-less tools/list envelope must fail closed");
    match err {
        BrokerError::Decode { endpoint, detail } => {
            assert_eq!(endpoint, "jnoccio-router");
            assert!(
                detail.contains("tools/list"),
                "decode detail must name tools/list, got {detail:?}"
            );
        }
        other => panic!("expected Decode error, got {other:?}"),
    }
}

#[tokio::test]
async fn empty_session_id_header_fails_closed() {
    // An initialize that returns 200 with a present-but-empty `mcp-session-id`
    // header must fail closed exactly like an absent header.
    let mut headers = BTreeMap::new();
    headers.insert("mcp-session-id".to_owned(), String::new());
    let bad_init = TransportResponse {
        status: 200,
        headers,
        body: json!({ "jsonrpc": "2.0", "id": 1, "result": {} }).to_string(),
    };
    let transport = CannedTransport::new(vec![bad_init]);
    let runtime = McpRuntime::new(session_endpoint(), transport.clone());

    let err = runtime
        .discover()
        .await
        .expect_err("an empty session id header must be an error");
    match err {
        BrokerError::MissingSessionId { endpoint } => assert_eq!(endpoint, "jeryu-forge"),
        other => panic!("expected MissingSessionId, got {other:?}"),
    }
}

#[tokio::test]
async fn non_success_initialize_status_fails_before_tools_list() {
    // A non-2xx status on the session-dialect initialize POST must surface as an
    // HttpStatus error before any tools/list is ever attempted.
    let bad_init = TransportResponse {
        status: 503,
        headers: BTreeMap::new(),
        body: "initialize unavailable".to_owned(),
    };
    let transport = CannedTransport::new(vec![bad_init]);
    let runtime = McpRuntime::new(session_endpoint(), transport.clone());

    let err = runtime
        .discover()
        .await
        .expect_err("a failed initialize must surface before tools/list");
    match err {
        BrokerError::HttpStatus {
            endpoint,
            status,
            body,
        } => {
            assert_eq!(endpoint, "jeryu-forge");
            assert_eq!(status, 503);
            assert_eq!(body, "initialize unavailable");
        }
        other => panic!("expected HttpStatus error, got {other:?}"),
    }
    // Only the initialize POST was sent; tools/list never ran.
    assert_eq!(transport.request_count(), 1);
}

#[tokio::test]
async fn session_dialect_missing_bearer_env_fails_before_initialize() {
    // On the session dialect, an unset configured bearer var must fail closed at
    // bearer resolution before the initialize handshake, sending nothing.
    let endpoint = McpEndpoint {
        name: "jeryu-secured".to_owned(),
        url: "http://127.0.0.1:18877/".to_owned(),
        requires_session: true,
        protocol_version: "2025-11-25".to_owned(),
        bearer_env: Some("JMCP_BROKER_TEST_UNSET_SESSION_TOKEN_VAR".to_owned()),
    };
    let transport = CannedTransport::new(vec![]);
    let runtime = McpRuntime::new(endpoint, transport.clone());

    let err = runtime
        .discover()
        .await
        .expect_err("an unset configured bearer var must fail closed");
    match err {
        BrokerError::MissingBearerToken(var) => {
            assert_eq!(var, "JMCP_BROKER_TEST_UNSET_SESSION_TOKEN_VAR");
        }
        other => panic!("expected MissingBearerToken, got {other:?}"),
    }
    // The initialize handshake never ran: resolution failed before transport use.
    assert_eq!(transport.request_count(), 0);
}

#[tokio::test]
async fn health_on_session_dialect_reports_reachable_after_init_and_list() {
    // The healthy session-dialect path: initialize then tools/list answer, so
    // health() reports reachable and names the negotiated protocol version.
    let list_body = json!({ "jsonrpc": "2.0", "id": 2, "result": { "tools": [] } });
    let transport = CannedTransport::new(vec![ok_initialize("sess-health"), ok_json(list_body)]);
    let runtime = McpRuntime::new(session_endpoint(), transport.clone());

    let health = runtime.health().await.expect("health succeeds");
    assert!(health.reachable);
    assert_eq!(health.kind, "mcp");
    assert!(health.detail.contains("jeryu-forge"));
    assert!(health.detail.contains("2025-11-25"));
    // initialize then tools/list.
    assert_eq!(transport.request_count(), 2);
}

#[tokio::test]
async fn health_on_session_dialect_surfaces_init_failure_as_typed_error() {
    // A failed initialize handshake must surface as a typed error through
    // health(), never as a reachable report.
    let bad_init = TransportResponse {
        status: 500,
        headers: BTreeMap::new(),
        body: "initialize crashed".to_owned(),
    };
    let transport = CannedTransport::new(vec![bad_init]);
    let runtime = McpRuntime::new(session_endpoint(), transport.clone());

    let err = runtime
        .health()
        .await
        .expect_err("an initialize failure must surface through health()");
    match err {
        BrokerError::HttpStatus {
            endpoint,
            status,
            body,
        } => {
            assert_eq!(endpoint, "jeryu-forge");
            assert_eq!(status, 500);
            assert_eq!(body, "initialize crashed");
        }
        other => panic!("expected HttpStatus error, got {other:?}"),
    }
    // health() failed at the initialize handshake: tools/list never ran.
    assert_eq!(transport.request_count(), 1);
}

// --- Fuzz / robustness: tools/call result decode + map_tool_result -----------
//
// map_tool_result derives `success` from `structuredContent.success` with an
// `unwrap_or(true)` default, then sets `failed = is_error || !success`. The
// laundering invariant is: an explicit failure signal — `isError: true` or
// `structuredContent.success: false` — must NEVER be mapped to a successful
// RuntimeOutcome (one whose `diagnostic_class` is None), and a hostile or
// edge-shaped 200-OK body must NEVER panic the decode/map path.

/// Invoke `jeryu.probe` against the sessionless dialect with a single canned
/// 200-OK `result` body, returning the mapped outcome (or the error). Used to
/// drive map_tool_result with adversarial `result` payloads with no network.
async fn invoke_with_result(result: Value) -> crate::Result<crate::RuntimeOutcome> {
    let body = json!({ "jsonrpc": "2.0", "id": 3, "result": result });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());
    runtime.invoke(McpCall::new("jeryu.probe", json!({}))).await
}

#[tokio::test]
async fn is_error_flag_is_never_laundered_into_a_success_outcome() {
    // A 200-OK tools/call result whose `isError` is set must surface as a
    // diagnosed (failed) outcome even when `structuredContent` omits `success`
    // entirely — the `unwrap_or(true)` success default must not erase it.
    let outcome = invoke_with_result(json!({
        "content": [{ "type": "text", "text": "boom" }],
        "structuredContent": { "data": { "n": 1 } },
        "isError": true
    }))
    .await
    .expect("a tool-error result still maps to an outcome, not a transport error");

    assert!(
        outcome.diagnostic_class.is_some(),
        "isError: true must set a diagnostic_class, not launder as success"
    );
}

#[tokio::test]
async fn structured_success_false_is_never_laundered_into_a_success_outcome() {
    // success: false with isError absent must still be a diagnosed failure.
    let outcome = invoke_with_result(json!({
        "structuredContent": { "success": false, "message": "denied", "data": null }
    }))
    .await
    .expect("a success:false result maps to an outcome, not a transport error");

    assert_eq!(
        outcome.diagnostic_class.as_deref(),
        Some("denied"),
        "success: false must carry its message as the diagnostic_class"
    );
}

#[tokio::test]
async fn is_error_wins_over_an_explicit_success_true_field() {
    // A contradictory envelope — isError: true alongside an explicit
    // success: true — must fail closed on the error flag, never report success.
    let outcome = invoke_with_result(json!({
        "structuredContent": { "success": true, "message": "ignore me", "data": { "ok": 1 } },
        "isError": true
    }))
    .await
    .expect("a contradictory result maps to an outcome");

    assert!(
        outcome.diagnostic_class.is_some(),
        "isError: true must win over an explicit success: true"
    );
}

#[tokio::test]
async fn is_error_with_non_object_structured_content_still_fails_closed() {
    // Hostile shape: structuredContent is a bare string (not the {success,
    // message, data} envelope) while isError is set. The `get("success")` lookup
    // on a non-object Value returns None, so the success default is true — the
    // isError flag must still carry the failure through without a panic, and the
    // non-object content becomes the (diagnosed) output.
    let outcome = invoke_with_result(json!({
        "structuredContent": "catastrophic backend error",
        "isError": true
    }))
    .await
    .expect("a non-object structuredContent with isError must not panic");

    assert!(
        outcome.diagnostic_class.is_some(),
        "isError: true with non-object content must not be laundered as success"
    );
    // With no `data` field reachable on a non-object, the whole value is output.
    assert_eq!(outcome.output, json!("catastrophic backend error"));
}

#[tokio::test]
async fn hostile_and_edge_structured_content_shapes_never_panic() {
    // Drive map_tool_result through a battery of arbitrary, ill-typed, and
    // boundary-valued `structuredContent` shapes. None may panic the decode/map
    // path; each must yield a typed outcome (or a typed Decode error), and a
    // shape carrying no failure signal must produce a clean (un-diagnosed)
    // outcome rather than a laundered error.
    let benign_shapes = vec![
        json!({}),
        json!({ "structuredContent": Value::Null }),
        json!({ "structuredContent": [] }),
        json!({ "structuredContent": [1, 2, 3] }),
        json!({ "structuredContent": "a bare string" }),
        json!({ "structuredContent": 42 }),
        json!({ "structuredContent": -0.0 }),
        json!({ "structuredContent": 1e308 }),
        json!({ "structuredContent": true }),
        json!({ "structuredContent": false }),
        // Deeply nested data must clone through without overflowing the mapper.
        json!({ "structuredContent": { "data": { "a": { "b": { "c": [[[[1]]]] } } } } }),
        // Unicode and control-ish text in the message field.
        json!({ "structuredContent": { "success": true, "message": "✓ \u{1f600} done\n\t" } }),
        // success present but the wrong JSON type — `as_bool` yields None, so the
        // success default applies; this must not panic regardless of mapping.
        json!({ "structuredContent": { "success": "false" } }),
        json!({ "structuredContent": { "success": 0 } }),
        json!({ "structuredContent": { "success": Value::Null } }),
        // message present but the wrong type — `as_str` yields None.
        json!({ "structuredContent": { "success": false, "message": 12345 } }),
        json!({ "structuredContent": { "success": false, "message": "" } }),
        // data of every primitive shape.
        json!({ "structuredContent": { "data": "text" } }),
        json!({ "structuredContent": { "data": [1, 2, 3] } }),
        json!({ "structuredContent": { "data": Value::Null } }),
    ];

    for shape in benign_shapes {
        // Must never panic; an Ok outcome must round-trip its fixed evidence.
        let outcome = invoke_with_result(shape.clone())
            .await
            .unwrap_or_else(|err| panic!("shape {shape} must not panic; got error {err:?}"));
        assert_eq!(
            outcome.evidence.len(),
            1,
            "every mapped outcome carries exactly one evidence record (shape {shape})"
        );
        assert_eq!(
            outcome.evidence[0].uri, "mcp://jnoccio-router/jeryu.probe",
            "evidence uri names the endpoint and tool (shape {shape})"
        );
        assert!(
            !outcome.redacted,
            "the mapper never sets redacted on its own (shape {shape})"
        );
    }

    // Explicit failure signals across hostile content shapes must all be
    // diagnosed, never laundered into a clean success.
    let failing_shapes = vec![
        json!({ "structuredContent": { "success": false }, "isError": false }),
        json!({ "structuredContent": [], "isError": true }),
        json!({ "structuredContent": 7, "isError": true }),
        json!({ "structuredContent": Value::Null, "isError": true }),
        json!({ "structuredContent": { "success": false, "data": { "x": 1 } } }),
    ];
    for shape in failing_shapes {
        let outcome = invoke_with_result(shape.clone())
            .await
            .unwrap_or_else(|err| panic!("shape {shape} must not panic; got error {err:?}"));
        assert!(
            outcome.diagnostic_class.is_some(),
            "an explicit failure signal must be diagnosed, not laundered (shape {shape})"
        );
    }
}

#[tokio::test]
async fn mismatched_response_id_is_rejected() {
    // A tools/call is sent with JSON-RPC id 3 (see build_call_request). A 200-OK
    // body that answers with a different id (99) cannot be trusted to answer this
    // call and must fail closed as an IdMismatch error, never a success outcome.
    let body = json!({
        "jsonrpc": "2.0",
        "id": 99,
        "result": {
            "structuredContent": { "success": true, "message": "ok", "data": { "n": 1 } },
            "isError": false
        }
    });
    let transport = CannedTransport::new(vec![ok_json(body)]);
    let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

    let err = runtime
        .invoke(McpCall::new("jeryu.probe", json!({})))
        .await
        .expect_err("a response id that does not match the request id must fail closed");
    match err {
        BrokerError::IdMismatch {
            endpoint,
            expected,
            got,
        } => {
            assert_eq!(endpoint, "jnoccio-router");
            assert_eq!(expected, "3");
            assert_eq!(got, "99");
        }
        other => panic!("expected IdMismatch error, got {other:?}"),
    }
}

#[test]
fn transport_request_debug_redacts_the_bearer_token() {
    // The {:?} rendering of a TransportRequest must never contain the token
    // value; a present bearer is shown only as the fixed "<redacted>" sentinel.
    let bearer_fixture = "loopback-bearer-fixture-value";
    let request = TransportRequest {
        url: "http://127.0.0.1:8765/mcp".to_owned(),
        headers: BTreeMap::new(),
        bearer: Some(bearer_fixture.to_owned()),
        body: json!({ "jsonrpc": "2.0", "id": 3 }),
    };

    let rendered = format!("{request:?}");
    assert!(
        !rendered.contains(bearer_fixture),
        "Debug output must not contain the bearer token, got {rendered}"
    );
    assert!(
        rendered.contains("<redacted>"),
        "a present bearer must render as <redacted>, got {rendered}"
    );

    // A None bearer renders as None and still carries no token.
    let no_bearer = TransportRequest {
        bearer: None,
        ..request
    };
    let rendered = format!("{no_bearer:?}");
    assert!(rendered.contains("bearer: None"), "got {rendered}");
}

#[tokio::test]
async fn non_object_top_level_result_fails_closed_as_decode() {
    // A 200-OK body whose top-level `result` is not an object cannot deserialize
    // into the JsonRpcResult shape, so it must fail closed as a typed Decode
    // error — never panic, never an empty-success outcome.
    for hostile_result in [json!("a string result"), json!([1, 2, 3]), json!(42)] {
        let body = json!({ "jsonrpc": "2.0", "id": 3, "result": hostile_result });
        let transport = CannedTransport::new(vec![ok_json(body)]);
        let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

        let err = runtime
            .invoke(McpCall::new("jeryu.probe", json!({})))
            .await
            .expect_err("a non-object result must fail closed");
        assert!(
            matches!(err, BrokerError::Decode { .. }),
            "non-object result {hostile_result} must be a Decode error, got {err:?}"
        );
    }
}

#[tokio::test]
async fn truncated_and_garbage_call_bodies_fail_closed_without_panic() {
    // Arbitrary non-JSON-RPC 200-OK call bodies must each fail closed as a typed
    // error rather than panicking or surfacing a success outcome. A body that is
    // not valid JSON-RPC at all fails as Decode; a body that happens to
    // deserialize into a thin default envelope (e.g. `null`, `[]`, `{}`) carries
    // a null id that never matches the request id 3, so it fails closed as
    // IdMismatch. Either typed error satisfies the fail-closed contract.
    let garbage_bodies = [
        String::new(),
        " ".to_owned(),
        "{".to_owned(),
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":".to_owned(),
        "null".to_owned(),
        "[]".to_owned(),
        "\u{feff}{}".to_owned(),
        "\u{0}\u{1}\u{2}".to_owned(),
    ];
    for body_text in garbage_bodies {
        let response = TransportResponse {
            status: 200,
            headers: BTreeMap::new(),
            body: body_text.clone(),
        };
        let transport = CannedTransport::new(vec![response]);
        let runtime = McpRuntime::new(sessionless_endpoint(), transport.clone());

        let err = runtime
            .invoke(McpCall::new("jeryu.probe", json!({})))
            .await
            .expect_err("a garbage call body must fail closed");
        assert!(
            matches!(
                err,
                BrokerError::Decode { .. } | BrokerError::IdMismatch { .. }
            ),
            "garbage body {body_text:?} must fail closed (Decode or IdMismatch), got {err:?}"
        );
    }
}
