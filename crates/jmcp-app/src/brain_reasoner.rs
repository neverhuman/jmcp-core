//! The cognition seam for the voice-brain.
//!
//! [`BrainReasoner`] is the one boundary between JMCP's session orchestration and
//! the actual model. [`JekkoReasoner`] is the live path — it wraps the auto-routed
//! [`LightCompleter`] over jnoccio-router (model/provider/key chosen server-side)
//! and parses a small JSON envelope `{answer, toolRequest?}`. [`ScriptedReasoner`]
//! is the deterministic offline double. A future live ZYAL session in jekko drops
//! in here without touching the orchestrator.

use std::sync::Arc;

use jmcp_adapter_jekko::{jnoccio_complete, LightCompleter};
use jmcp_domain::{BrainResponse, ReasoningContext};

use crate::{AppError, AppResult};

/// One reasoning step over the assembled context.
pub trait BrainReasoner: Send + Sync {
    /// Produce an answer (and optional tool request) for `ctx`.
    fn reason(&self, ctx: &ReasoningContext) -> AppResult<BrainResponse>;
}

/// The live reasoner: auto-routed completion over jnoccio-router.
pub struct JekkoReasoner {
    client: Arc<dyn LightCompleter>,
}

impl JekkoReasoner {
    /// Wrap an explicit completer (used in tests with a canned client).
    pub fn new(client: Arc<dyn LightCompleter>) -> Self {
        Self { client }
    }

    /// Build the production reasoner from the environment-configured jnoccio
    /// transport (`JNOCCIO_BASE_URL`, optional `JNOCCIO_API_KEY` bearer).
    pub fn from_env() -> Self {
        Self {
            client: Arc::new(jmcp_adapter_jekko::HttpJekkoClient::from_env()),
        }
    }
}

impl BrainReasoner for JekkoReasoner {
    fn reason(&self, ctx: &ReasoningContext) -> AppResult<BrainResponse> {
        let prompt = render_prompt(ctx);
        let text = complete_blocking(self.client.clone(), prompt)?;
        Ok(parse_response(&text))
    }
}

/// A deterministic reasoner for offline tests, driven by a closure over context.
pub struct ScriptedReasoner {
    script: Box<dyn Fn(&ReasoningContext) -> BrainResponse + Send + Sync>,
}

impl ScriptedReasoner {
    /// Drive responses from `script`, which sees the full assembled context.
    pub fn new(
        script: impl Fn(&ReasoningContext) -> BrainResponse + Send + Sync + 'static,
    ) -> Self {
        Self {
            script: Box::new(script),
        }
    }
}

impl BrainReasoner for ScriptedReasoner {
    fn reason(&self, ctx: &ReasoningContext) -> AppResult<BrainResponse> {
        Ok((self.script)(ctx))
    }
}

/// Render the reasoning context into a single auto-routed prompt.
///
/// The model is asked to answer and may emit a JSON envelope when it wants JMCP
/// to run a tool; plain prose is accepted too (treated as a tool-free answer).
fn render_prompt(ctx: &ReasoningContext) -> String {
    let mut prompt = String::new();
    prompt.push_str(&ctx.system_capsule);
    prompt.push_str("\n\nConversation so far:\n");
    if ctx.history.is_empty() {
        prompt.push_str("(none)\n");
    } else {
        for turn in &ctx.history {
            prompt.push_str(&format!(
                "User: {}\nAssistant: {}\n",
                turn.user_input, turn.answer
            ));
        }
    }
    if !ctx.tool_results.is_empty() {
        prompt.push_str("\nTool results this turn:\n");
        for result in &ctx.tool_results {
            prompt.push_str(&format!(
                "- {} [{}]: {}\n",
                result.capability, result.status, result.summary
            ));
        }
    }
    prompt.push_str(&format!("\nUser: {}\n", ctx.user_input));
    prompt.push_str(
        "\nReply as JSON: {\"answer\": string, \"toolRequest\": {\"capability\": string, \
         \"input\": object} | null}. Request a tool only when you need live data; \
         otherwise set toolRequest to null. Plain prose is also accepted as the answer.",
    );
    prompt
}

/// Parse the model's reply into a [`BrainResponse`].
///
/// A well-formed JSON object is parsed directly; anything else (including prose
/// with no envelope) becomes a tool-free answer carrying the raw text.
fn parse_response(text: &str) -> BrainResponse {
    if let Some(parsed) = extract_json_object(text) {
        if let Ok(response) = serde_json::from_str::<BrainResponse>(&parsed) {
            if !response.answer.trim().is_empty() || response.tool_request.is_some() {
                return response;
            }
        }
    }
    BrainResponse {
        answer: text.trim().to_owned(),
        ..Default::default()
    }
}

/// Slice out the first balanced-looking JSON object span, if any.
fn extract_json_object(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end > start {
        Some(text[start..=end].to_owned())
    } else {
        None
    }
}

/// Block on one async completion from a synchronous context.
///
/// Mirrors the broker's `invoke_runtime_blocking`: a scoped thread runs a
/// current-thread Tokio runtime so the call works whether or not a runtime is
/// already active on the caller.
fn complete_blocking(client: Arc<dyn LightCompleter>, prompt: String) -> AppResult<String> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let executor = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(AppError::Io)?;
                executor
                    .block_on(async { jnoccio_complete(client.as_ref(), &prompt).await })
                    .map_err(|err| {
                        AppError::State(format!("brain reasoner completion failed: {err}"))
                    })
            })
            .join()
            .map_err(|_| AppError::State("brain reasoner thread panicked".to_owned()))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use jmcp_domain::{BrainTurnSummary, ToolInvocation};

    struct CannedCompleter {
        reply: String,
    }

    #[async_trait]
    impl LightCompleter for CannedCompleter {
        async fn complete(&self, _prompt: &str) -> anyhow::Result<String> {
            Ok(self.reply.clone())
        }
    }

    fn ctx_with(history: Vec<BrainTurnSummary>, user: &str) -> ReasoningContext {
        ReasoningContext {
            system_capsule: "SYSTEM".to_owned(),
            history,
            user_input: user.to_owned(),
            tool_results: Vec::new(),
        }
    }

    #[test]
    fn scripted_reasoner_sees_history_for_memory_recall() {
        let reasoner = ScriptedReasoner::new(|ctx| BrainResponse {
            answer: format!(
                "prior={}",
                ctx.history
                    .last()
                    .map(|t| t.answer.as_str())
                    .unwrap_or("none")
            ),
            ..Default::default()
        });
        let history = vec![BrainTurnSummary {
            user_input: "remember 7".to_owned(),
            answer: "stored 7".to_owned(),
        }];
        let out = reasoner.reason(&ctx_with(history, "recall")).unwrap();
        assert_eq!(out.answer, "prior=stored 7");
    }

    #[test]
    fn jekko_reasoner_parses_tool_request_envelope() {
        let client = Arc::new(CannedCompleter {
            reply: r#"{"answer":"checking status","toolRequest":{"capability":"veox.status","input":{}}}"#
                .to_owned(),
        });
        let out = JekkoReasoner::new(client)
            .reason(&ctx_with(Vec::new(), "status?"))
            .unwrap();
        assert_eq!(out.answer, "checking status");
        assert_eq!(
            out.tool_request,
            Some(ToolInvocation {
                capability: "veox.status".to_owned(),
                input: serde_json::json!({}),
            })
        );
    }

    #[test]
    fn jekko_reasoner_accepts_plain_prose() {
        let client = Arc::new(CannedCompleter {
            reply: "jeryu is the code-graph backend.".to_owned(),
        });
        let out = JekkoReasoner::new(client)
            .reason(&ctx_with(Vec::new(), "what is jeryu"))
            .unwrap();
        assert_eq!(out.answer, "jeryu is the code-graph backend.");
        assert!(out.tool_request.is_none());
    }
}
