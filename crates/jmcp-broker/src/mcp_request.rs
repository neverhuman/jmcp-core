use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::McpCall;

use super::{
    McpRuntime, TransportRequest, HEADER_METHOD, HEADER_PROTOCOL_VERSION, HEADER_SESSION_ID,
    HEADER_TOOL_NAME,
};

impl McpRuntime {
    /// Build the request for an `initialize` handshake (session dialect only).
    pub(super) fn build_initialize_request(&self, bearer: Option<String>) -> TransportRequest {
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
    pub(super) fn build_list_request(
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
    pub(super) fn build_call_request(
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
}
