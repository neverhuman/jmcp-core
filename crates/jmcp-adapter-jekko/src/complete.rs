//! Light prompt -> text completion door for jnoccio.
//!
//! The caller supplies only a prompt; model, provider, and key selection are
//! owned entirely by jnoccio-fusion. The transport is abstracted behind
//! [`LightCompleter`] so [`jnoccio_complete`] is verifiable offline with a
//! canned client. At runtime [`HttpJekkoClient`] reuses the auto-routed
//! fusion-chat path (OpenAI-compatible `/v1/chat/completions` under the
//! `jnoccio/jnoccio-fusion` alias); the optional bearer is never logged.

use crate::{HttpJekkoClient, JekkoClient, JekkoRunRequest, DEFAULT_MODEL};
use anyhow::{Context, Result};
use async_trait::async_trait;

/// One auto-routed prompt -> text completion against jnoccio.
///
/// Implemented by [`HttpJekkoClient`] at runtime and by a canned client in
/// tests. The caller never names a model, provider, or key.
#[async_trait]
pub trait LightCompleter: Send + Sync {
    /// Run one auto-routed completion and return the assistant text.
    async fn complete(&self, prompt: &str) -> Result<String>;
}

#[async_trait]
impl LightCompleter for HttpJekkoClient {
    async fn complete(&self, prompt: &str) -> Result<String> {
        // Reuse the auto-routed fusion-chat path: target the fusion alias so the
        // router picks the underlying model + provider + key server-side. JMCP
        // never names a concrete model and never logs the optional bearer.
        let outcome = self
            .run(JekkoRunRequest {
                prompt: prompt.to_owned(),
                cwd: String::new(),
                model: DEFAULT_MODEL.to_owned(),
            })
            .await?;
        outcome
            .assistant_text
            .filter(|text| !text.is_empty())
            .context("jnoccio completion returned no text")
    }
}

/// Run one light, auto-routed prompt -> text completion against jnoccio.
///
/// The caller passes only a prompt. The supplied [`LightCompleter`] owns the
/// transport; in production wire [`HttpJekkoClient::from_env`], which routes
/// through jnoccio-fusion's OpenAI-compatible `/v1/chat/completions` under the
/// `jnoccio/jnoccio-fusion` alias so model, provider, and key are chosen by the
/// router (never by JMCP). Fail-closed: an empty or erroring response is an
/// error, never a silent empty string.
pub async fn jnoccio_complete(client: &dyn LightCompleter, prompt: &str) -> Result<String> {
    client.complete(prompt).await
}
