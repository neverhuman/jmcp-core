use crate::HttpJekkoClient;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// JSON-RPC 2.0 envelope for an MCP `tools/call` request.
#[derive(Debug, Serialize)]
struct JsonRpcRequest<'a> {
    jsonrpc: &'a str,
    id: &'a str,
    method: &'a str,
    params: ToolCallParams<'a>,
}

/// `params` of an MCP `tools/call`: the tool name plus its arguments object.
#[derive(Debug, Serialize)]
struct ToolCallParams<'a> {
    name: &'a str,
    arguments: Value,
}

/// JSON-RPC 2.0 response envelope. Both `result` and `error` are optional so a
/// thin or error-only body still deserializes.
#[derive(Debug, Default, Deserialize)]
struct JsonRpcResponse {
    #[serde(default)]
    result: Option<ToolCallResult>,
    #[serde(default)]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Default, Deserialize)]
struct JsonRpcError {
    #[serde(default)]
    message: Option<String>,
}

/// The MCP `tools/call` result. We only care about `structuredContent`; the
/// human-readable `content` blocks are ignored.
#[derive(Debug, Default, Deserialize)]
struct ToolCallResult {
    #[serde(default)]
    #[serde(rename = "structuredContent")]
    structured_content: Value,
}

/// Issue one JSON-RPC `tools/call` and return the parsed `structuredContent`.
pub(super) async fn call_tool(
    client: &HttpJekkoClient,
    name: &str,
    arguments: Value,
) -> Result<Value> {
    let url = format!("{}/mcp", client.jnoccio_base_url.trim_end_matches('/'));
    let body = JsonRpcRequest {
        jsonrpc: "2.0",
        id: "1",
        method: "tools/call",
        params: ToolCallParams { name, arguments },
    };
    let mut builder = client.http.post(&url).json(&body);
    if let Some(key) = &client.api_key {
        builder = builder.bearer_auth(key);
    }
    let response = builder
        .send()
        .await
        .with_context(|| format!("jnoccio worker {name} request failed"))?;
    let http_status = response.status();
    if !http_status.is_success() {
        anyhow::bail!("jnoccio worker {name} returned {http_status}");
    }
    let rpc: JsonRpcResponse = response
        .json()
        .await
        .with_context(|| format!("jnoccio worker {name} response was not valid JSON"))?;
    if let Some(error) = rpc.error {
        let message = match error.message {
            Some(message) => message,
            None => "unknown error".to_owned(),
        };
        anyhow::bail!("jnoccio worker {name} error: {}", message);
    }
    let structured_content = match rpc.result {
        Some(result) => result.structured_content,
        None => Value::Null,
    };
    Ok(structured_content)
}
