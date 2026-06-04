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
        "id": 5,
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
