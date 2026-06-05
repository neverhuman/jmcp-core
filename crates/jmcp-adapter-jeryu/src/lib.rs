//! Jeryu forge adapter.
//!
//! Consumes the read surface of Jeryu, a local GitHub-compatible forge with a
//! REST API (Axum) and an MCP tool catalog, as a JMCP [`Adapter`]. CI run
//! evidence is fetched from the `GET {base}/api/v1/ci/runs/{id}/evidence`
//! surface (equivalent to the `jeryu.get_ci_run_jobs` MCP tool) and liveness
//! from `GET {base}/health`. The HTTP surface is abstracted behind
//! [`JeryuClient`] so the work-order -> evidence mapping is tested
//! deterministically without a live forge. Failures are fail-closed: an
//! unreachable or erroring forge returns an error, never a silent empty result.

use anyhow::{Context, Result};
use async_trait::async_trait;
use chrono::Utc;
use jmcp_adapter_sdk::{fail_closed, Adapter};
use jmcp_domain::{Evidence, ServiceCard, WorkOrder};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

mod ecosystem;
mod repos;
#[cfg(test)]
mod tests;

pub use ecosystem::{EcosystemRepo, EcosystemSnapshot, EcosystemTool, JeryuEcosystem};

const DEFAULT_JERYU_BASE_URL: &str = "http://127.0.0.1:8787";
const JERYU_BASE_URL_ENV: &str = "JERYU_BASE_URL";
const JMCP_JERYU_URL_ENV: &str = "JMCP_JERYU_URL";
const DEFAULT_TIMEOUT_SECS: u64 = 60;

/// A single artifact attached to a Jeryu CI run (logs, junit, sbom, ...).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct JeryuArtifact {
    pub kind: String,
    pub reference: String,
    #[serde(default)]
    pub digest: Option<String>,
}

/// The normalized evidence bundle for a Jeryu CI run.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct JeryuCiRun {
    pub run_id: String,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub commit_sha: Option<String>,
    #[serde(default)]
    pub artifacts: Vec<JeryuArtifact>,
}

/// Transport abstraction over the Jeryu forge read surface.
///
/// Implemented by [`HttpJeryuClient`] at runtime and by deterministic stubs in
/// tests, so the adapter's mapping logic is verifiable without a live forge.
#[async_trait]
pub trait JeryuClient: Send + Sync {
    /// Liveness probe for the forge.
    async fn health(&self) -> Result<()>;
    /// Fetch the CI evidence bundle for a run id.
    async fn ci_run_evidence(&self, run_id: &str) -> Result<JeryuCiRun>;
}

/// HTTP client driving the Jeryu forge REST API (`:8787` by default).
///
/// The base URL and the optional bearer token come from the environment and are
/// never logged. See [`HttpJeryuClient::from_env`].
#[derive(Clone)]
pub struct HttpJeryuClient {
    pub(crate) http: reqwest::Client,
    pub(crate) base_url: String,
    pub(crate) api_key: Option<String>,
}

impl HttpJeryuClient {
    /// Build a client from `JERYU_BASE_URL`, falling back to `JMCP_JERYU_URL`,
    /// and the optional `JERYU_API_KEY` (sent as a bearer token; never logged).
    pub fn from_env() -> Self {
        let http = match reqwest::Client::builder()
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .build()
        {
            Ok(client) => client,
            Err(_) => reqwest::Client::new(),
        };
        Self {
            http,
            base_url: preferred_base_url(
                std::env::var(JERYU_BASE_URL_ENV).ok(),
                std::env::var(JMCP_JERYU_URL_ENV).ok(),
            ),
            api_key: match std::env::var("JERYU_API_KEY").ok() {
                Some(value) if !value.is_empty() => Some(value),
                _ => None,
            },
        }
    }

    pub(crate) fn authed(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(key) = &self.api_key {
            builder.bearer_auth(key)
        } else {
            builder
        }
    }
}

#[async_trait]
impl JeryuClient for HttpJeryuClient {
    async fn health(&self) -> Result<()> {
        let url = format!("{}/health", self.base_url.trim_end_matches('/'));
        let response = self
            .authed(self.http.get(&url))
            .send()
            .await
            .context("jeryu health request failed")?;
        if response.status().is_success() {
            Ok(())
        } else {
            anyhow::bail!("jeryu health returned {}", response.status());
        }
    }

    async fn ci_run_evidence(&self, run_id: &str) -> Result<JeryuCiRun> {
        let url = format!(
            "{}/api/v1/ci/runs/{}/evidence",
            self.base_url.trim_end_matches('/'),
            run_id
        );
        let response = self
            .authed(self.http.get(&url))
            .send()
            .await
            .context("jeryu ci evidence request failed")?;
        let status = response.status();
        if !status.is_success() {
            anyhow::bail!("jeryu ci evidence returned {status}");
        }
        response
            .json()
            .await
            .context("jeryu ci evidence response was not valid JSON")
    }
}

/// JMCP adapter that reads CI evidence from the Jeryu forge.
pub struct JeryuAdapter {
    client: Arc<dyn JeryuClient>,
}

impl Default for JeryuAdapter {
    fn default() -> Self {
        Self::new(Arc::new(HttpJeryuClient::from_env()))
    }
}

impl JeryuAdapter {
    /// Build an adapter over an arbitrary [`JeryuClient`] (used by tests to
    /// inject a deterministic stub).
    pub fn new(client: Arc<dyn JeryuClient>) -> Self {
        Self { client }
    }
}

#[async_trait]
impl Adapter for JeryuAdapter {
    fn service_card(&self) -> ServiceCard {
        ServiceCard {
            name: "jeryu".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            subjects: vec!["*/jeryu/*".to_owned()],
            capabilities: vec![
                "forge".to_owned(),
                "ci-evidence".to_owned(),
                "snapshot".to_owned(),
            ],
        }
    }

    async fn execute(&self, work_order: &WorkOrder) -> Result<Vec<Evidence>> {
        if !is_forge_kind(&work_order.task.kind) {
            return Err(fail_closed("jeryu"));
        }
        // Liveness is checked first so an unreachable forge fails closed rather
        // than surfacing a confusing not-found from the evidence read.
        self.client.health().await?;
        let run_id = run_id_for(work_order)?;
        let run = self.client.ci_run_evidence(&run_id).await?;
        Ok(evidence_for(&run))
    }
}

fn is_forge_kind(kind: &str) -> bool {
    matches!(kind, "jeryu.ci" | "jeryu.evidence" | "jeryu.snapshot")
}

fn run_id_for(work_order: &WorkOrder) -> Result<String> {
    match non_empty_owned(
        work_order
            .task
            .payload
            .get("run_id")
            .and_then(|value| value.as_str())
            .map(str::to_owned),
    ) {
        Some(value) => Ok(value),
        None => anyhow::bail!("jeryu work order missing run_id"),
    }
}

fn evidence_for(run: &JeryuCiRun) -> Vec<Evidence> {
    let now = Utc::now();
    let mut evidence = vec![Evidence {
        kind: "jeryu.ci-run".to_owned(),
        uri: format!("jeryu://ci/run/{}", run.run_id),
        captured_at: now,
    }];
    if let Some(status) = &run.status {
        evidence.push(Evidence {
            kind: "jeryu.ci-run.status".to_owned(),
            uri: format!("jeryu://ci/run/{}/status/{status}", run.run_id),
            captured_at: now,
        });
    }
    if let Some(commit) = &run.commit_sha {
        evidence.push(Evidence {
            kind: "jeryu.ci-run.commit".to_owned(),
            uri: format!("jeryu://commit/{commit}"),
            captured_at: now,
        });
    }
    for artifact in &run.artifacts {
        let kind = if artifact.kind.is_empty() {
            "unknown"
        } else {
            artifact.kind.as_str()
        };
        let uri = match artifact.digest.as_deref() {
            Some(digest) => {
                let bare = digest.strip_prefix("sha256:").unwrap_or(digest);
                format!("jeryu://artifact/{}#sha256:{bare}", artifact.reference)
            }
            None => artifact.reference.clone(),
        };
        evidence.push(Evidence {
            kind: format!("jeryu.artifact.{kind}"),
            uri,
            captured_at: now,
        });
    }
    // A deterministic digest over the full run identity binds the evidence set
    // to a concrete forge state for replay/audit: run id, status, commit, and
    // every artifact (kind, reference, digest) are length-delimited so distinct
    // forge states never collide.
    let mut hasher = Sha256::new();
    hasher.update(field(&run.run_id));
    hasher.update(field(run.status.as_deref().unwrap_or("")));
    hasher.update(field(run.commit_sha.as_deref().unwrap_or("")));
    for artifact in &run.artifacts {
        hasher.update(field(&artifact.kind));
        hasher.update(field(&artifact.reference));
        hasher.update(field(artifact.digest.as_deref().unwrap_or("")));
    }
    let digest = hex::encode(hasher.finalize());
    evidence.push(Evidence {
        kind: "jeryu.ci-run.digest".to_owned(),
        uri: format!("sha256:{digest}"),
        captured_at: now,
    });
    evidence
}

/// Length-delimit a field before hashing so that concatenated boundaries are
/// unambiguous (e.g. `"ab"+"c"` cannot collide with `"a"+"bc"`).
fn field(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

fn preferred_base_url(jeryu_base_url: Option<String>, jmcp_jeryu_url: Option<String>) -> String {
    non_empty_owned(jeryu_base_url)
        .or_else(|| non_empty_owned(jmcp_jeryu_url))
        .unwrap_or_else(|| DEFAULT_JERYU_BASE_URL.to_owned())
}

fn non_empty_owned(value: Option<String>) -> Option<String> {
    match value {
        Some(value) => Some(value),
        _ => None,
    }
}
