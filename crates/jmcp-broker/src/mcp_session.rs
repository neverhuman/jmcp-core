use crate::parse::{map_tool_result, trim_body, JsonRpcResponse};
use crate::{BrokerError, McpCall, Result, RuntimeOutcome};

use super::{McpRuntime, TransportRequest};

impl McpRuntime {
    /// Deliver `request`, enforce HTTP success, and decode the JSON-RPC envelope.
    ///
    /// The request's own JSON-RPC `id` is captured before sending and the decoded
    /// response is rejected with [`BrokerError::IdMismatch`] when its `id` does
    /// not match, so a misrouted or stale body can never answer this call.
    pub(super) async fn deliver(&self, request: TransportRequest) -> Result<JsonRpcResponse> {
        let expected_id = request.body.get("id").cloned().unwrap_or_default();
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
        if rpc.id != expected_id {
            return Err(BrokerError::IdMismatch {
                endpoint: self.endpoint.name.clone(),
                expected: expected_id.to_string(),
                got: rpc.id.to_string(),
            });
        }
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
    pub(super) async fn ensure_session(&self) -> Result<Option<String>> {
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
    pub(super) async fn call(&self, call: McpCall) -> Result<RuntimeOutcome> {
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
