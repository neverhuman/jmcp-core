use std::time::Duration;

/// Environment variable holding the jeryu-mcp base URL.
const JERYU_MCP_ADDR_ENV: &str = "JMCP_JERYU_MCP_ADDR";
/// Loopback default when [`JERYU_MCP_ADDR_ENV`] is unset.
const JERYU_MCP_ADDR_DEFAULT: &str = "http://127.0.0.1:8787";
/// Environment variable holding the jeryu-mcp bearer token (never logged).
const JERYU_MCP_BEARER_ENV: &str = "JMCP_JERYU_MCP_TOKEN";
/// Environment variable holding the jnoccio-router MCP base URL.
const JNOCCIO_MCP_ADDR_ENV: &str = "JMCP_JNOCCIO_MCP_ADDR";
/// Loopback default for jnoccio-router MCP.
const JNOCCIO_MCP_ADDR_DEFAULT: &str = "http://127.0.0.1:8765";
/// Optional jnoccio-router bearer token.
const JNOCCIO_MCP_BEARER_ENV: &str = "JMCP_JNOCCIO_MCP_TOKEN";
/// Protocol version the session-based jeryu-mcp dialect negotiates.
const JERYU_MCP_PROTOCOL: &str = "2025-11-25";
/// Protocol version used by the sessionless jnoccio-router MCP dialect.
const JNOCCIO_MCP_PROTOCOL: &str = "2025-06-18";
/// Bound connection establishment to keep black-holed MCP endpoints fail-closed.
const JERYU_MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Bound the full request so broker calls cannot hang indefinitely.
const JERYU_MCP_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The production MCP runtime for the loopback jeryu-mcp endpoint.
///
/// The base URL is read from `JMCP_JERYU_MCP_ADDR` (default
/// `http://127.0.0.1:8787`). If `JMCP_JERYU_MCP_TOKEN` is set, it is read at
/// call time and carried only as an Authorization header. Tests inject a canned
/// runtime via `AppState::with_runtime`.
pub(crate) fn default_jeryu_mcp_runtime() -> jmcp_broker::McpRuntime {
    let url = match std::env::var(JERYU_MCP_ADDR_ENV) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => JERYU_MCP_ADDR_DEFAULT.to_owned(),
    };
    let endpoint = jmcp_broker::McpEndpoint {
        name: "jeryu-mcp".to_owned(),
        url,
        requires_session: true,
        protocol_version: JERYU_MCP_PROTOCOL.to_owned(),
        bearer_env: optional_bearer_env(JERYU_MCP_BEARER_ENV),
    };
    runtime_for_endpoint(endpoint)
}

pub(crate) fn default_jnoccio_mcp_runtime() -> jmcp_broker::McpRuntime {
    let url = match std::env::var(JNOCCIO_MCP_ADDR_ENV) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => JNOCCIO_MCP_ADDR_DEFAULT.to_owned(),
    };
    let endpoint = jmcp_broker::McpEndpoint {
        name: "jnoccio-router".to_owned(),
        url,
        requires_session: false,
        protocol_version: JNOCCIO_MCP_PROTOCOL.to_owned(),
        bearer_env: optional_bearer_env(JNOCCIO_MCP_BEARER_ENV),
    };
    runtime_for_endpoint(endpoint)
}

fn optional_bearer_env(env_key: &str) -> Option<String> {
    std::env::var(env_key)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|_| env_key.to_owned())
}

fn runtime_for_endpoint(endpoint: jmcp_broker::McpEndpoint) -> jmcp_broker::McpRuntime {
    let http = reqwest::Client::builder()
        .connect_timeout(JERYU_MCP_CONNECT_TIMEOUT)
        .timeout(JERYU_MCP_REQUEST_TIMEOUT)
        .build()
        .expect("jeryu-mcp http client configuration is valid");
    let transport = std::sync::Arc::new(jmcp_broker::mcp::ReqwestTransport::new(
        http,
        endpoint.name.clone(),
    ));
    jmcp_broker::McpRuntime::new(endpoint, transport)
}
