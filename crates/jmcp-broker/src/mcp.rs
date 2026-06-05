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

use crate::parse::map_tool_list;
use crate::{
    BrokerError, DiscoveredTool, McpCall, Result, RuntimeHealth, RuntimeOutcome, ToolRuntime,
};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::RwLock;

#[path = "mcp_request.rs"]
mod request;
#[path = "mcp_session.rs"]
mod session;
#[path = "mcp_transport.rs"]
mod transport;

pub use transport::ReqwestTransport;

/// Header name carrying the JSON-RPC method (both dialects accept it; the
/// session dialect requires it).
pub(super) const HEADER_METHOD: &str = "Mcp-Method";
/// Header name carrying the session id on the session dialect.
pub(super) const HEADER_SESSION_ID: &str = "Mcp-Session-Id";
/// Header name carrying the negotiated protocol version on the session dialect.
pub(super) const HEADER_PROTOCOL_VERSION: &str = "MCP-Protocol-Version";
/// Header name carrying the tool name on a session-dialect `tools/call`.
pub(super) const HEADER_TOOL_NAME: &str = "Mcp-Name";

/// A single MCP HTTP request to be delivered by an [`McpTransport`].
///
/// `bearer` is the resolved token value (or `None`); an implementation that
/// logs requests MUST NOT log this field. The [`std::fmt::Debug`] impl is
/// manual and prints the bearer only as `<redacted>` / `None`, so the secret
/// can never leak through a `{:?}` log line, panic message, or test snapshot.
#[derive(Clone)]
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

impl std::fmt::Debug for TransportRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the token value: a present bearer is rendered as the fixed
        // sentinel "<redacted>" so a `{:?}` of this struct cannot leak the secret.
        let bearer = match self.bearer {
            Some(_) => "<redacted>",
            None => "None",
        };
        f.debug_struct("TransportRequest")
            .field("url", &self.url)
            .field("headers", &self.headers)
            .field("bearer", &format_args!("{bearer}"))
            .field("body", &self.body)
            .finish()
    }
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
