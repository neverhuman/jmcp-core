//! Standalone broker substrate for JMCP tool runtimes.
//!
//! A [`ToolRuntime`] is a uniform, fail-closed surface over a remote tool
//! provider: it discovers the provider's tools, reports liveness, and invokes a
//! named tool either as a dry run or for real. Every invocation returns a
//! normalized [`RuntimeOutcome`] carrying the raw tool output, the
//! [`jmcp_domain::Evidence`] the call produced, a redaction flag, and an
//! optional diagnostic class for triage.
//!
//! This crate is Phase-0-independent: it depends only on the committed
//! [`jmcp_domain`] types (notably [`jmcp_domain::Evidence`]) and never on
//! uncommitted toolplane types. The concrete [`mcp::McpRuntime`] drives both the
//! session-based jeryu-mcp transport (protocol `2025-11-25`, loopback) and the
//! sessionless jnoccio-router transport (protocol `2025-06-18`) behind a single
//! injectable [`mcp::McpTransport`] so the wire mapping is unit-tested with no
//! network. Bearer tokens are read from the configured environment variable and
//! are never logged.

use async_trait::async_trait;
use jmcp_domain::Evidence;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod cli;
pub mod jankurai;
pub mod mcp;
mod parse;

pub use cli::{CliExec, CliInvocation, CliOutput, CliRuntime, CliSpec};
pub use jankurai::{
    JankuraiAudit, JankuraiCap, JankuraiCliRuntime, JankuraiDecision, JankuraiFinding,
};
pub use mcp::{McpEndpoint, McpRuntime, McpTransport, TransportRequest, TransportResponse};

/// Result alias for broker operations.
pub type Result<T> = std::result::Result<T, BrokerError>;

/// One tool a runtime exposes, as discovered via `tools/list`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct DiscoveredTool {
    /// Wire name of the tool (e.g. `jeryu.get_system_snapshot`).
    pub name: String,
    /// Human-readable description of what the tool does.
    pub description: String,
    /// JSON Schema describing the tool's accepted arguments.
    pub input_schema: Value,
    /// True when the provider annotates the tool as side-effect free.
    pub read_only: bool,
}

/// Liveness report for a runtime.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RuntimeHealth {
    /// Whether the runtime answered a liveness probe.
    pub reachable: bool,
    /// The runtime kind that produced this report.
    pub kind: String,
    /// Concrete, human-readable liveness detail.
    pub detail: String,
}

/// A request to invoke a named tool with a JSON arguments object.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct McpCall {
    /// The tool to invoke (the provider's wire name).
    pub tool: String,
    /// Arguments object passed to the tool.
    pub arguments: Value,
}

impl McpCall {
    /// Build a call for `tool` with the given `arguments`.
    pub fn new(tool: impl Into<String>, arguments: Value) -> Self {
        Self {
            tool: tool.into(),
            arguments,
        }
    }
}

/// The normalized outcome of a tool invocation.
///
/// `output` is the provider's structured payload (the `structuredContent.data`
/// of an MCP `tools/call`, or the structured content itself when no `data`
/// field is present). `evidence` records what the call observed for replay and
/// audit. `redacted` is set when the runtime stripped or withheld content.
/// `diagnostic_class` carries a triage label when the provider reported a
/// tool-level error envelope.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RuntimeOutcome {
    /// Structured tool output.
    pub output: Value,
    /// Evidence captured by the call.
    pub evidence: Vec<Evidence>,
    /// Whether the runtime redacted any content from `output`.
    pub redacted: bool,
    /// Triage label set when the provider reported a tool-level failure.
    pub diagnostic_class: Option<String>,
}

/// A uniform, fail-closed surface over a remote tool provider.
#[async_trait]
pub trait ToolRuntime: Send + Sync {
    /// Stable identifier for this runtime kind (e.g. `mcp`).
    fn kind(&self) -> &str;

    /// Discover the tools this runtime exposes.
    async fn discover(&self) -> Result<Vec<DiscoveredTool>>;

    /// Probe the runtime for liveness.
    async fn health(&self) -> Result<RuntimeHealth>;

    /// Execute a tool as a dry run (no durable side effects requested).
    async fn dry_run(&self, call: McpCall) -> Result<RuntimeOutcome>;

    /// Execute a tool for real.
    async fn invoke(&self, call: McpCall) -> Result<RuntimeOutcome>;
}

/// Fail-closed error surface for broker operations.
///
/// Every unreachable, unconfigured, or malformed condition is a typed error
/// with a concrete message; the broker never degrades a failure to a silent
/// empty success.
#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    /// The named endpoint was not present in the runtime configuration.
    #[error("endpoint not configured: {0}")]
    EndpointNotConfigured(String),

    /// A required bearer token environment variable was unset or empty.
    #[error("bearer token environment variable {0} is unset or empty")]
    MissingBearerToken(String),

    /// A session-based endpoint had no session established before a tool call.
    #[error("session not established for endpoint {0}")]
    SessionNotEstablished(String),

    /// The transport could not deliver the request (network, DNS, refused).
    #[error("transport request to {endpoint} failed: {detail}")]
    Transport {
        /// The endpoint that was being contacted.
        endpoint: String,
        /// Concrete transport-level detail.
        detail: String,
    },

    /// The provider returned a non-success HTTP status.
    #[error("endpoint {endpoint} returned HTTP {status}: {body}")]
    HttpStatus {
        /// The endpoint that responded.
        endpoint: String,
        /// The HTTP status code.
        status: u16,
        /// The (trimmed) response body for triage.
        body: String,
    },

    /// The response body was not the expected JSON-RPC shape.
    #[error("endpoint {endpoint} returned an undecodable body: {detail}")]
    Decode {
        /// The endpoint that responded.
        endpoint: String,
        /// What failed to decode.
        detail: String,
    },

    /// The provider returned a JSON-RPC response whose correlation id did not
    /// match the request id, so the body cannot be trusted to answer this call.
    #[error("endpoint {endpoint} returned JSON-RPC id {got} for request id {expected}")]
    IdMismatch {
        /// The endpoint that responded.
        endpoint: String,
        /// The request's JSON-RPC id.
        expected: String,
        /// The (mismatched) id the response carried.
        got: String,
    },

    /// The provider returned a JSON-RPC error envelope.
    #[error("endpoint {endpoint} JSON-RPC error {code}: {message}")]
    JsonRpc {
        /// The endpoint that responded.
        endpoint: String,
        /// The JSON-RPC error code.
        code: i64,
        /// The JSON-RPC error message.
        message: String,
    },

    /// A session initialize handshake did not yield a usable session id.
    #[error("endpoint {endpoint} initialize did not return a session id")]
    MissingSessionId {
        /// The endpoint that responded.
        endpoint: String,
    },

    /// A CLI runtime could not spawn or run the configured process.
    #[error("cli tool {tool} process failed: {detail}")]
    Process {
        /// The CLI tool whose process layer failed.
        tool: String,
        /// Concrete process-level detail (spawn refused, timeout, signal).
        detail: String,
    },

    /// A CLI tool exited with a non-zero status.
    #[error("cli tool {tool} exited with status {status}: {stderr}")]
    NonZeroExit {
        /// The CLI tool that exited non-zero.
        tool: String,
        /// The reported exit status (or `-1` when terminated by a signal).
        status: i32,
        /// The (trimmed) stderr captured for triage.
        stderr: String,
    },

    /// A structured artifact a tool was supposed to write could not be read or
    /// decoded into the expected typed shape.
    #[error("structured artifact for {tool} at {path} could not be read: {detail}")]
    Artifact {
        /// The tool whose artifact failed.
        tool: String,
        /// The artifact path that was expected.
        path: String,
        /// What failed to read or decode.
        detail: String,
    },

    /// A requested runtime kind was not present in the discovery registry.
    #[error("no runtime registered for kind {0}")]
    RuntimeNotRegistered(String),
}

/// A registry of [`ToolRuntime`]s keyed by kind, providing dynamic discovery
/// across every registered runtime and a kind-keyed route to one runtime.
///
/// The registry is fail-closed: [`route`](ToolBroker::route) returns a typed
/// [`BrokerError::RuntimeNotRegistered`] for an unknown kind, and
/// [`discover_all`](ToolBroker::discover_all) surfaces the first runtime error
/// rather than silently dropping a provider's catalog.
#[derive(Default)]
pub struct ToolBroker {
    runtimes: Vec<Box<dyn ToolRuntime>>,
}

impl ToolBroker {
    /// Construct an empty registry.
    pub fn new() -> Self {
        Self {
            runtimes: Vec::new(),
        }
    }

    /// Register one runtime. The runtime's [`kind`](ToolRuntime::kind) becomes
    /// its route key. Builder-style so callers can chain registrations.
    pub fn register(mut self, runtime: Box<dyn ToolRuntime>) -> Self {
        self.runtimes.push(runtime);
        self
    }

    /// The kinds currently registered, in registration order.
    pub fn kinds(&self) -> Vec<&str> {
        self.runtimes.iter().map(|runtime| runtime.kind()).collect()
    }

    /// Look up the runtime registered for `kind`.
    ///
    /// When more than one runtime shares a kind, the first registered wins; the
    /// resolution is deterministic in registration order. An unknown kind is a
    /// typed [`BrokerError::RuntimeNotRegistered`], never a silent miss.
    pub fn route(&self, kind: &str) -> Result<&dyn ToolRuntime> {
        self.runtimes
            .iter()
            .find(|runtime| runtime.kind() == kind)
            .map(|runtime| runtime.as_ref())
            .ok_or_else(|| BrokerError::RuntimeNotRegistered(kind.to_owned()))
    }

    /// Discover every registered runtime's tools and aggregate them into one
    /// deduped catalog.
    ///
    /// Each discovered tool is tagged with the kind of the runtime that
    /// produced it, so two runtimes exposing the same wire name remain
    /// distinguishable. Dedup is by `(kind, name)`: the first occurrence wins
    /// and later duplicates from the same runtime are dropped. The catalog is
    /// sorted by `(kind, name)` for deterministic output. A discovery error
    /// from any runtime fails the whole aggregation closed.
    pub async fn discover_all(&self) -> Result<Vec<CatalogEntry>> {
        let mut seen: std::collections::BTreeSet<(String, String)> =
            std::collections::BTreeSet::new();
        let mut catalog = Vec::new();
        for runtime in &self.runtimes {
            let kind = runtime.kind().to_owned();
            let tools = runtime.discover().await?;
            for tool in tools {
                let key = (kind.clone(), tool.name.clone());
                if seen.insert(key) {
                    catalog.push(CatalogEntry {
                        kind: kind.clone(),
                        tool,
                    });
                }
            }
        }
        catalog.sort_by(|left, right| {
            left.kind
                .cmp(&right.kind)
                .then_with(|| left.tool.name.cmp(&right.tool.name))
        });
        Ok(catalog)
    }
}

/// One entry in an aggregated discovery catalog: the tool plus the kind of the
/// runtime that exposes it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct CatalogEntry {
    /// The runtime kind that exposes this tool.
    pub kind: String,
    /// The discovered tool.
    pub tool: DiscoveredTool,
}

#[cfg(test)]
mod cli_tests;
#[cfg(test)]
mod jankurai_tests;
#[cfg(test)]
mod registry_tests;
#[cfg(test)]
mod tests;
