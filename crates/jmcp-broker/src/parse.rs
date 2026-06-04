//! JSON-RPC envelope decoding and result mapping for the MCP runtime.
//!
//! These types and functions are pure (no network, no transport): they decode a
//! JSON-RPC 2.0 response body and map an MCP `tools/list` / `tools/call` result
//! into the broker's normalized [`DiscoveredTool`] / [`RuntimeOutcome`] shapes,
//! so the wire mapping is unit-tested in isolation.

use crate::{DiscoveredTool, RuntimeOutcome};
use chrono::Utc;
use jmcp_domain::Evidence;
use serde::Deserialize;
use serde_json::Value;

/// JSON-RPC 2.0 response envelope. Both `result` and `error` are optional so an
/// error-only or thin body still deserializes.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct JsonRpcResponse {
    /// The JSON-RPC correlation id, echoed from the request. Defaults to
    /// `Value::Null` when absent so a thin body still deserializes; the
    /// transport layer rejects a response whose id does not match the request.
    #[serde(default)]
    pub(crate) id: serde_json::Value,
    #[serde(default)]
    pub(crate) result: Option<JsonRpcResult>,
    #[serde(default)]
    pub(crate) error: Option<JsonRpcError>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct JsonRpcError {
    pub(crate) code: i64,
    #[serde(default)]
    pub(crate) message: Option<String>,
}

/// The MCP result object. `tools` is populated for `tools/list`; the rest carry
/// a `tools/call` payload.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct JsonRpcResult {
    #[serde(default)]
    tools: Vec<RawTool>,
    #[serde(default)]
    #[serde(rename = "structuredContent")]
    structured_content: Value,
    #[serde(default)]
    #[serde(rename = "isError")]
    is_error: bool,
}

/// One tool entry from `tools/list`.
#[derive(Debug, Default, Deserialize)]
struct RawTool {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    #[serde(rename = "inputSchema")]
    input_schema: Value,
    #[serde(default)]
    annotations: RawAnnotations,
}

/// MCP tool annotations; only `readOnlyHint` is surfaced today.
#[derive(Debug, Default, Deserialize)]
struct RawAnnotations {
    #[serde(default)]
    #[serde(rename = "readOnlyHint")]
    read_only_hint: bool,
}

/// Map a `tools/list` result into [`DiscoveredTool`]s.
pub(crate) fn map_tool_list(result: &JsonRpcResult) -> Vec<DiscoveredTool> {
    result
        .tools
        .iter()
        .map(|tool| DiscoveredTool {
            name: tool.name.clone(),
            description: tool.description.clone(),
            input_schema: tool.input_schema.clone(),
            read_only: tool.annotations.read_only_hint,
        })
        .collect()
}

/// Map a `tools/call` result into a [`RuntimeOutcome`].
///
/// The MCP `structuredContent` envelope is `{ success, message, data }`. The
/// `data` field (or the whole envelope when `data` is absent) becomes `output`.
/// A failure — either the `isError` flag or `success: false` — sets
/// `diagnostic_class` to a concrete label so the caller can triage without the
/// call having panicked. Evidence records the endpoint and tool for replay.
pub(crate) fn map_tool_result(
    endpoint: &str,
    tool: &str,
    result: &JsonRpcResult,
) -> RuntimeOutcome {
    let structured = &result.structured_content;
    let success = structured
        .get("success")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let failed = result.is_error || !success;

    let output = match structured.get("data") {
        Some(data) => data.clone(),
        None => structured.clone(),
    };

    let diagnostic_class = if failed {
        let message = structured
            .get("message")
            .and_then(Value::as_str)
            .filter(|message| !message.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("tool {tool} reported failure"));
        Some(message)
    } else {
        None
    };

    let captured_at = Utc::now();
    let evidence = vec![Evidence {
        kind: "mcp.tools_call".to_owned(),
        uri: format!("mcp://{endpoint}/{tool}"),
        captured_at,
    }];

    RuntimeOutcome {
        output,
        evidence,
        redacted: false,
        diagnostic_class,
    }
}

/// Trim a response body for inclusion in an error message.
pub(crate) fn trim_body(body: &str) -> String {
    const MAX: usize = 512;
    let trimmed = body.trim();
    if trimmed.len() <= MAX {
        trimmed.to_owned()
    } else {
        // Truncate on a UTF-8 char boundary: an upstream body whose byte MAX
        // lands inside a multi-byte char would otherwise panic the slice.
        let end = (0..=MAX)
            .rev()
            .find(|&i| trimmed.is_char_boundary(i))
            .unwrap_or(0);
        format!("{}…", &trimmed[..end])
    }
}

#[cfg(test)]
mod trim_body_tests {
    use super::trim_body;

    #[test]
    fn truncates_on_a_char_boundary_without_panicking() {
        // 511 ASCII bytes then multi-byte chars, so byte 512 lands inside a char.
        let body = format!("{}{}", "a".repeat(511), "€".repeat(4));
        let out = trim_body(&body); // must not panic on a non-boundary slice
        assert!(out.ends_with('…'));
        let kept = out.trim_end_matches('…');
        assert!(kept.len() <= 512);
        assert!(body.starts_with(kept)); // truncated on a real boundary
    }

    #[test]
    fn keeps_short_bodies_verbatim() {
        assert_eq!(trim_body("  hi  "), "hi");
    }
}
