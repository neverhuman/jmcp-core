//! Light prompt -> text completion door for jnoccio.
//!
//! The caller supplies only a prompt; model, provider, and key selection are
//! owned entirely by jnoccio-fusion. The transport is abstracted behind
//! [`LightCompleter`] so [`jnoccio_complete`] is verifiable offline with a
//! canned client. At runtime [`HttpJekkoClient`] reuses the auto-routed
//! fusion-chat path (OpenAI-compatible `/v1/chat/completions` under the
//! `jnoccio/jnoccio-fusion` alias); the optional bearer is never logged.

use crate::{HttpJekkoClient, JekkoClient, JekkoRunOutcome, JekkoRunRequest, DEFAULT_MODEL};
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
        require_text(outcome)
    }
}

/// Fail-closed filter over a run outcome's assistant text.
///
/// A missing, empty, or whitespace-only `assistant_text` is an error, never a
/// silent empty string. Pulled out of the [`LightCompleter`] impl so the
/// fail-closed contract is verifiable offline, without the gated live service.
fn require_text(outcome: JekkoRunOutcome) -> Result<String> {
    outcome
        .assistant_text
        .filter(|text| !text.trim().is_empty())
        .context("jnoccio completion returned no text")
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

#[cfg(test)]
mod tests {
    use super::require_text;
    use crate::JekkoRunOutcome;

    fn outcome_with(assistant_text: Option<String>) -> JekkoRunOutcome {
        JekkoRunOutcome {
            run_ref: "run-offline".to_owned(),
            assistant_text,
            artifacts: Vec::new(),
            success: true,
            error: None,
        }
    }

    #[test]
    fn non_empty_text_is_ok() {
        let text = require_text(outcome_with(Some("hello".to_owned())))
            .expect("non-empty assistant text must yield Ok");
        assert_eq!(text, "hello");
    }

    #[test]
    fn missing_text_fails_closed() {
        assert!(
            require_text(outcome_with(None)).is_err(),
            "absent assistant text must fail closed, never a silent empty string"
        );
    }

    #[test]
    fn empty_text_fails_closed() {
        assert!(
            require_text(outcome_with(Some(String::new()))).is_err(),
            "empty assistant text must fail closed, never a silent empty string"
        );
    }

    #[test]
    fn whitespace_only_text_fails_closed() {
        assert!(
            require_text(outcome_with(Some("   \n\t ".to_owned()))).is_err(),
            "whitespace-only assistant text must fail closed like an empty string"
        );
    }
}
