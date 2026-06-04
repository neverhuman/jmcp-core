use async_trait::async_trait;

use crate::{BrokerError, Result};

use super::{McpTransport, TransportRequest, TransportResponse};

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
