//! MCP-driven [`ToolRuntime`] implementation.
//!
//! [`McpRuntime`] speaks JSON-RPC 2.0 over an injectable [`McpTransport`] and
//! drives two MCP wire dialects from one configuration:
//!
//! * **session-based** (jeryu-mcp, protocol `2025-11-25`): an `initialize` POST
//!   mints an `Mcp-Session-Id` that every subsequent request echoes, alongside
//!   `MCP-Protocol-Version`, `Mcp-Method`, and (for `tools/call`) `Mcp-Name`
//!   headers. The bind is loopback-only on the server side.
//! * **sessionless** (jnoccio-router, protocol `2025-06-18`): each `tools/list`
//!   / `tools/call` is an independent POST to `/mcp` with no session header.
//!
//! The HTTP layer is the [`McpTransport`] trait so tests inject an in-memory
//! transport returning canned JSON-RPC bodies — there is no real network in the
//! unit tests. The bearer token is read from the configured environment
//! variable and is carried only as the `Authorization` header value; it is
//! never written to a log or error message.

use crate::parse::{map_tool_list, map_tool_result, trim_body, JsonRpcResponse};
use crate::{
    BrokerError, DiscoveredTool, McpCall, Result, RuntimeHealth, RuntimeOutcome, ToolRuntime,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Header name carrying the JSON-RPC method (both dialects accept it; the
/// session dialect requires it).
const HEADER_METHOD: &str = "Mcp-Method";
/// Header name carrying the session id on the session dialect.
const HEADER_SESSION_ID: &str = "Mcp-Session-Id";
/// Header name carrying the negotiated protocol version on the session dialect.
const HEADER_PROTOCOL_VERSION: &str = "MCP-Protocol-Version";
/// Header name carrying the tool name on a session-dialect `tools/call`.
const HEADER_TOOL_NAME: &str = "Mcp-Name";

/// A single MCP HTTP request to be delivered by an [`McpTransport`].
///
/// `bearer` is the resolved token value (or `None`); an implementation that
/// logs requests MUST NOT log this field.
#[derive(Clone, Debug)]
pub struct TransportRequest {
    /// Absolute URL to POST to.
    pub url: String,
    /// Header name/value pairs to attach (sorted for deterministic tests).
    pub headers: BTreeMap<String, String>,
    /// Resolved bearer token, attached as `Authorization: Bearer <token>`.
    pub bearer: Option<String>,
    /// JSON-RPC request body.
    pub body: Value,
}

/// The result of delivering a [`TransportRequest`].
#[derive(Clone, Debug)]
pub struct TransportResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response header name/value pairs (lowercased names, as Axum normalizes).
    pub headers: BTreeMap<String, String>,
    /// Raw response body bytes as UTF-8 text.
    pub body: String,
}

/// The injectable HTTP layer. Production uses [`ReqwestTransport`]; tests inject
/// an in-memory implementation returning canned JSON-RPC bodies.
#[async_trait]
pub trait McpTransport: Send + Sync {
    /// Deliver one request and return the raw response.
    async fn send(&self, request: TransportRequest) -> Result<TransportResponse>;
}

/// Configuration for one MCP endpoint.
#[derive(Clone, Debug)]
pub struct McpEndpoint {
    /// Stable name of this endpoint (used in error messages).
    pub name: String,
    /// Base URL; requests POST to `{url}/mcp`.
    pub url: String,
    /// True for the session-based dialect (jeryu-mcp `2025-11-25`); false for
    /// the sessionless dialect (jnoccio-router `2025-06-18`).
    pub requires_session: bool,
    /// Protocol version this endpoint declares.
    pub protocol_version: String,
    /// Name of the environment variable holding the bearer token, if any.
    pub bearer_env: Option<String>,
}

impl McpEndpoint {
    /// The POST URL: `{url}/mcp` with any trailing slash on `url` removed.
    fn post_url(&self) -> String {
        format!("{}/mcp", self.url.trim_end_matches('/'))
    }

    /// Resolve the configured bearer token from the environment.
    ///
    /// Returns `Ok(None)` when no `bearer_env` is configured. When a variable is
    /// configured but unset or empty, this fails closed with
    /// [`BrokerError::MissingBearerToken`] rather than sending an unauthenticated
    /// request.
    fn resolve_bearer(&self) -> Result<Option<String>> {
        match &self.bearer_env {
            None => Ok(None),
            Some(env_key) => match std::env::var(env_key) {
                Ok(value) if !value.is_empty() => Ok(Some(value)),
                _ => Err(BrokerError::MissingBearerToken(env_key.clone())),
            },
        }
    }
}

/// An MCP-driven [`ToolRuntime`] bound to a single endpoint over an injectable
/// transport.
pub struct McpRuntime {
    endpoint: McpEndpoint,
    transport: Arc<dyn McpTransport>,
    /// Cached session id for the session dialect; always `None` for sessionless.
    session_id: Arc<RwLock<Option<String>>>,
}

impl McpRuntime {
    /// Construct a runtime over `endpoint` using `transport`.
    pub fn new(endpoint: McpEndpoint, transport: Arc<dyn McpTransport>) -> Self {
        Self {
            endpoint,
            transport,
            session_id: Arc::new(RwLock::new(None)),
        }
    }

    /// The configured endpoint.
    pub fn endpoint(&self) -> &McpEndpoint {
        &self.endpoint
    }

    /// Build the request for an `initialize` handshake (session dialect only).
    fn build_initialize_request(&self, bearer: Option<String>) -> TransportRequest {
        let mut headers = BTreeMap::new();
        headers.insert(HEADER_METHOD.to_owned(), "initialize".to_owned());
        TransportRequest {
            url: self.endpoint.post_url(),
            headers,
            bearer,
            body: json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": self.endpoint.protocol_version,
                    "capabilities": { "tools": {} },
                    "clientInfo": {
                        "name": "jmcp-broker",
                        "version": env!("CARGO_PKG_VERSION"),
                    }
                }
            }),
        }
    }

    /// Build a `tools/list` request for the configured dialect.
    fn build_list_request(
        &self,
        bearer: Option<String>,
        session: Option<&str>,
    ) -> TransportRequest {
        let mut headers = BTreeMap::new();
        headers.insert(HEADER_METHOD.to_owned(), "tools/list".to_owned());
        if self.endpoint.requires_session {
            headers.insert(
                HEADER_PROTOCOL_VERSION.to_owned(),
                self.endpoint.protocol_version.clone(),
            );
            if let Some(session) = session {
                headers.insert(HEADER_SESSION_ID.to_owned(), session.to_owned());
            }
        }
        TransportRequest {
            url: self.endpoint.post_url(),
            headers,
            bearer,
            body: json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": { "cursor": Value::Null }
            }),
        }
    }

    /// Build a `tools/call` request for the configured dialect.
    fn build_call_request(
        &self,
        call: &McpCall,
        bearer: Option<String>,
        session: Option<&str>,
    ) -> TransportRequest {
        let mut headers = BTreeMap::new();
        headers.insert(HEADER_METHOD.to_owned(), "tools/call".to_owned());
        if self.endpoint.requires_session {
            headers.insert(
                HEADER_PROTOCOL_VERSION.to_owned(),
                self.endpoint.protocol_version.clone(),
            );
            headers.insert(HEADER_TOOL_NAME.to_owned(), call.tool.clone());
            if let Some(session) = session {
                headers.insert(HEADER_SESSION_ID.to_owned(), session.to_owned());
            }
        }
        TransportRequest {
            url: self.endpoint.post_url(),
            headers,
            bearer,
            body: json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": call.tool,
                    "arguments": call.arguments,
                }
            }),
        }
    }

    /// Deliver `request`, enforce HTTP success, and decode the JSON-RPC envelope.
    async fn deliver(&self, request: TransportRequest) -> Result<JsonRpcResponse> {
        let response = self.transport.send(request).await?;
        if !(200..300).contains(&response.status) {
            return Err(BrokerError::HttpStatus {
                endpoint: self.endpoint.name.clone(),
                status: response.status,
                body: trim_body(&response.body),
            });
        }
        let rpc: JsonRpcResponse =
            serde_json::from_str(&response.body).map_err(|err| BrokerError::Decode {
                endpoint: self.endpoint.name.clone(),
                detail: err.to_string(),
            })?;
        if let Some(error) = rpc.error {
            return Err(BrokerError::JsonRpc {
                endpoint: self.endpoint.name.clone(),
                code: error.code,
                message: error.message.unwrap_or_else(|| "unknown error".to_owned()),
            });
        }
        Ok(rpc)
    }

    /// Ensure a session id exists for the session dialect, minting one via
    /// `initialize` on first use. Sessionless endpoints return `Ok(None)`.
    async fn ensure_session(&self) -> Result<Option<String>> {
        if !self.endpoint.requires_session {
            return Ok(None);
        }
        if let Some(existing) = self.session_id.read().await.clone() {
            return Ok(Some(existing));
        }
        let bearer = self.endpoint.resolve_bearer()?;
        let request = self.build_initialize_request(bearer);
        let response = self.transport.send(request).await?;
        if !(200..300).contains(&response.status) {
            return Err(BrokerError::HttpStatus {
                endpoint: self.endpoint.name.clone(),
                status: response.status,
                body: trim_body(&response.body),
            });
        }
        // The session id is delivered as the `mcp-session-id` response header
        // (lowercased by Axum), not in the JSON-RPC body.
        let session = response
            .headers
            .get("mcp-session-id")
            .map(String::to_owned)
            .filter(|value| !value.is_empty())
            .ok_or(BrokerError::MissingSessionId {
                endpoint: self.endpoint.name.clone(),
            })?;
        *self.session_id.write().await = Some(session.clone());
        Ok(Some(session))
    }

    /// Shared body of `dry_run` / `invoke`: build the `tools/call`, deliver it,
    /// and map the structured content into a [`RuntimeOutcome`].
    async fn call(&self, call: McpCall) -> Result<RuntimeOutcome> {
        let session = self.ensure_session().await?;
        let bearer = self.endpoint.resolve_bearer()?;
        let request = self.build_call_request(&call, bearer, session.as_deref());
        let rpc = self.deliver(request).await?;
        let result = rpc.result.ok_or_else(|| BrokerError::Decode {
            endpoint: self.endpoint.name.clone(),
            detail: format!(
                "tools/call for {} returned neither result nor error",
                call.tool
            ),
        })?;
        Ok(map_tool_result(&self.endpoint.name, &call.tool, &result))
    }
}

#[async_trait]
impl ToolRuntime for McpRuntime {
    fn kind(&self) -> &str {
        "mcp"
    }

    async fn discover(&self) -> Result<Vec<DiscoveredTool>> {
        let session = self.ensure_session().await?;
        let bearer = self.endpoint.resolve_bearer()?;
        let request = self.build_list_request(bearer, session.as_deref());
        let rpc = self.deliver(request).await?;
        let result = rpc.result.ok_or_else(|| BrokerError::Decode {
            endpoint: self.endpoint.name.clone(),
            detail: "tools/list returned neither result nor error".to_owned(),
        })?;
        Ok(map_tool_list(&result))
    }

    async fn health(&self) -> Result<RuntimeHealth> {
        // Liveness for both dialects is "the endpoint answered a tools/list".
        // ensure_session() exercises the initialize handshake on the session
        // dialect, so a session failure surfaces as a typed error here too.
        self.discover().await?;
        Ok(RuntimeHealth {
            reachable: true,
            kind: self.kind().to_owned(),
            detail: format!(
                "endpoint {} answered tools/list (protocol {})",
                self.endpoint.name, self.endpoint.protocol_version
            ),
        })
    }

    async fn dry_run(&self, call: McpCall) -> Result<RuntimeOutcome> {
        self.call(call).await
    }

    async fn invoke(&self, call: McpCall) -> Result<RuntimeOutcome> {
        self.call(call).await
    }
}

/// Production transport over `reqwest`.
///
/// Attaches each header and the bearer token (as `Authorization`) and returns
/// the raw status/headers/body. Transport-level failures map to
/// [`BrokerError::Transport`]; the bearer token never appears in any error.
pub struct ReqwestTransport {
    http: reqwest::Client,
    endpoint_name: String,
}

impl ReqwestTransport {
    /// Build a transport using `client`, tagging errors with `endpoint_name`.
    pub fn new(client: reqwest::Client, endpoint_name: impl Into<String>) -> Self {
        Self {
            http: client,
            endpoint_name: endpoint_name.into(),
        }
    }
}

#[async_trait]
impl McpTransport for ReqwestTransport {
    async fn send(&self, request: TransportRequest) -> Result<TransportResponse> {
        let mut builder = self.http.post(&request.url).json(&request.body);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if let Some(token) = &request.bearer {
            builder = builder.bearer_auth(token);
        }
        let response = builder.send().await.map_err(|err| BrokerError::Transport {
            endpoint: self.endpoint_name.clone(),
            detail: err.to_string(),
        })?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                value
                    .to_str()
                    .ok()
                    .map(|value| (name.as_str().to_lowercase(), value.to_owned()))
            })
            .collect();
        let body = response
            .text()
            .await
            .map_err(|err| BrokerError::Transport {
                endpoint: self.endpoint_name.clone(),
                detail: err.to_string(),
            })?;
        Ok(TransportResponse {
            status,
            headers,
            body,
        })
    }
}
