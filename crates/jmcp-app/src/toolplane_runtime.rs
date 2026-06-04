use std::time::Duration;

/// Environment variable holding the jeryu-mcp base URL.
const JERYU_MCP_ADDR_ENV: &str = "JMCP_JERYU_MCP_ADDR";
/// Loopback default when [`JERYU_MCP_ADDR_ENV`] is unset.
const JERYU_MCP_ADDR_DEFAULT: &str = "http://127.0.0.1:9778";
/// Environment variable holding the jeryu-mcp bearer token (never logged).
const JERYU_MCP_BEARER_ENV: &str = "JMCP_JERYU_MCP_TOKEN";
/// Protocol version the session-based jeryu-mcp dialect negotiates.
const JERYU_MCP_PROTOCOL: &str = "2025-11-25";
/// Bound connection establishment to keep black-holed MCP endpoints fail-closed.
const JERYU_MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Bound the full request so broker calls cannot hang indefinitely.
const JERYU_MCP_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The production MCP runtime for the loopback jeryu-mcp endpoint.
///
/// The base URL is read from `JMCP_JERYU_MCP_ADDR` (default
/// `http://127.0.0.1:9778`); the bearer token is read at call time from
/// `JMCP_JERYU_MCP_TOKEN` and is carried only as an Authorization header. Tests
/// inject a canned runtime via `AppState::with_runtime`.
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
        bearer_env: Some(JERYU_MCP_BEARER_ENV.to_owned()),
    };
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
