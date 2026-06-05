//! Persistent voice-brain session orchestration (JMCP owns the memory).
//!
//! jekko/ZYAL is sessionless from JMCP's side, so a [`VoiceBrainSession`] holds
//! the conversation here and each turn is reasoned with the accumulated history
//! plus a live system capsule. When the reasoner asks for a tool, JMCP routes it
//! through the gated broker ([`AppState::call_tool`]) and feeds the result back
//! in a bounded ReAct loop, so the brain can act under policy without ever
//! touching a backend directly.

use chrono::Utc;
use jmcp_domain::{
    BrainToolCall, BrainToolResult, BrainTurn, BrainTurnSummary, PersonaCapsule,
    PersonaPromotionState, ReasoningContext, ToolCallRequest, ToolCallStatus, ToolObservation,
    VoiceBrainSession,
};
use serde_json::Value;
use uuid::Uuid;

use crate::brain_capsule::build_system_capsule;
use crate::brain_reasoner::BrainReasoner;
use crate::{AppError, AppResult, AppState};

/// Bounded conversation memory folded into each reasoning context.
const MAX_HISTORY: usize = 12;
/// Bounded ReAct depth: at most this many gated tool calls per turn.
const MAX_TOOL_STEPS: usize = 2;
/// Cap on the tool-result digest fed back into the reasoner.
const SUMMARY_LIMIT: usize = 200;

impl AppState {
    /// Create and persist an empty voice-brain session, bound to the active
    /// promoted persona (if any).
    pub fn create_brain_session(&self) -> AppResult<VoiceBrainSession> {
        let now = Utc::now();
        let session = VoiceBrainSession {
            id: Uuid::new_v4(),
            persona_id: self.active_persona()?.map(|persona| persona.id),
            turns: Vec::new(),
            created_at: now,
            updated_at: now,
        };
        self.store
            .lock()
            .expect("store lock")
            .record_voice_brain_session(&session)?;
        Ok(session)
    }

    /// Fetch a session by id.
    pub fn get_brain_session(&self, id: Uuid) -> AppResult<Option<VoiceBrainSession>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .get_voice_brain_session(id)?)
    }

    /// List all sessions, most-recently-updated first by the store's ordering.
    pub fn list_brain_sessions(&self) -> AppResult<Vec<VoiceBrainSession>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_voice_brain_sessions()?)
    }

    /// Run one conversation turn: assemble context, reason, run any requested
    /// tool through policy (bounded ReAct), record and persist the turn.
    pub fn run_brain_turn(
        &self,
        session_id: Uuid,
        user_input: &str,
        reasoner: &dyn BrainReasoner,
    ) -> AppResult<BrainTurn> {
        let mut session = self
            .get_brain_session(session_id)?
            .ok_or_else(|| AppError::State(format!("brain session not found: {session_id}")))?;

        let system_capsule =
            build_system_capsule(&self.list_capabilities()?, self.active_persona()?.as_ref());
        let history = recent_history(&session);

        let mut tool_results: Vec<BrainToolResult> = Vec::new();
        let mut tool_calls: Vec<BrainToolCall> = Vec::new();

        // ReAct loop: reason, optionally run one gated tool, repeat up to the
        // step cap. Break with the terminal response's answer/tags.
        let (answer, tags) = loop {
            let ctx = ReasoningContext {
                system_capsule: system_capsule.clone(),
                history: history.clone(),
                user_input: user_input.to_owned(),
                tool_results: tool_results.clone(),
            };
            let response = reasoner.reason(&ctx)?;

            match response.tool_request {
                Some(request) if tool_calls.len() < MAX_TOOL_STEPS => {
                    let (call, result) = self.run_brain_tool(&request.capability, request.input);
                    tool_calls.push(call);
                    tool_results.push(result);
                }
                _ => break (response.answer, response.tags),
            }
        };

        let turn = BrainTurn {
            id: Uuid::new_v4(),
            user_input: user_input.to_owned(),
            answer,
            tool_calls,
            tags,
            created_at: Utc::now(),
        };
        session.turns.push(turn.clone());
        session.updated_at = Utc::now();
        self.store
            .lock()
            .expect("store lock")
            .record_voice_brain_session(&session)?;
        Ok(turn)
    }

    /// Route one brain-requested tool through the gated broker, mapping the
    /// outcome (including policy denial or an unknown capability) into a recorded
    /// call plus a digest the reasoner can use on the next step.
    fn run_brain_tool(&self, capability: &str, input: Value) -> (BrainToolCall, BrainToolResult) {
        let request = ToolCallRequest {
            input,
            reason: Some("voice-brain in-session tool call".to_owned()),
            lease_holder: None,
            idempotency_key: None,
            approval_work_order_id: None,
        };
        match self.call_tool(capability, request) {
            Ok(observation) => {
                let status = status_label(observation.status);
                (
                    BrainToolCall {
                        capability: capability.to_owned(),
                        status: status.clone(),
                        observation_id: Some(observation.id),
                    },
                    BrainToolResult {
                        capability: capability.to_owned(),
                        status,
                        summary: summarize_output(&observation),
                    },
                )
            }
            Err(err) => (
                BrainToolCall {
                    capability: capability.to_owned(),
                    status: "failed".to_owned(),
                    observation_id: None,
                },
                BrainToolResult {
                    capability: capability.to_owned(),
                    status: "failed".to_owned(),
                    summary: format!("tool unavailable: {err}"),
                },
            ),
        }
    }

    /// Run one turn against the live, env-configured jnoccio reasoner.
    ///
    /// Convenience over [`AppState::run_brain_turn`] for the API surface; the
    /// offline tests drive `run_brain_turn` directly with a scripted reasoner.
    pub fn run_brain_turn_live(&self, session_id: Uuid, user_input: &str) -> AppResult<BrainTurn> {
        let reasoner = crate::brain_reasoner::JekkoReasoner::from_env();
        self.run_brain_turn(session_id, user_input, &reasoner)
    }

    /// The active persona: the most recently updated promoted capsule, if any.
    pub(crate) fn active_persona(&self) -> AppResult<Option<PersonaCapsule>> {
        let mut promoted: Vec<PersonaCapsule> = self
            .store
            .lock()
            .expect("store lock")
            .list_persona_capsules()?
            .into_iter()
            .filter(|capsule| capsule.promotion_state == PersonaPromotionState::Promoted)
            .collect();
        promoted.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
        Ok(promoted.pop())
    }
}

fn recent_history(session: &VoiceBrainSession) -> Vec<BrainTurnSummary> {
    let start = session.turns.len().saturating_sub(MAX_HISTORY);
    session.turns[start..]
        .iter()
        .map(|turn| BrainTurnSummary {
            user_input: turn.user_input.clone(),
            answer: turn.answer.clone(),
        })
        .collect()
}

fn status_label(status: ToolCallStatus) -> String {
    match status {
        ToolCallStatus::Planned => "planned",
        ToolCallStatus::DryRunReady => "dry_run_ready",
        ToolCallStatus::Completed => "completed",
        ToolCallStatus::Denied => "denied",
        ToolCallStatus::Quarantined => "quarantined",
        ToolCallStatus::Failed => "failed",
        ToolCallStatus::Cancelled => "cancelled",
    }
    .to_owned()
}

fn summarize_output(observation: &ToolObservation) -> String {
    let rendered = observation.output.to_string();
    let mut summary: String = rendered.chars().take(SUMMARY_LIMIT).collect();
    if rendered.chars().count() > SUMMARY_LIMIT {
        summary.push('…');
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain_reasoner::ScriptedReasoner;
    use jmcp_domain::{BrainResponse, ToolInvocation};
    use jmcp_store::SqliteStore;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[test]
    fn turn_two_recalls_turn_one_from_session_memory() {
        let app = state();
        let session = app.create_brain_session().unwrap();
        // Turn 1: state a fact.
        let r1 = ScriptedReasoner::new(|_ctx| BrainResponse {
            answer: "the favorite number is 7".to_owned(),
            ..Default::default()
        });
        app.run_brain_turn(session.id, "remember my number is 7", &r1)
            .unwrap();
        // Turn 2: the reasoner can only answer correctly if it saw turn-1 history.
        let r2 = ScriptedReasoner::new(|ctx| BrainResponse {
            answer: ctx
                .history
                .iter()
                .find_map(|turn| turn.answer.contains('7').then(|| "recalled 7".to_owned()))
                .unwrap_or_else(|| "no memory".to_owned()),
            ..Default::default()
        });
        let turn2 = app
            .run_brain_turn(session.id, "what was my number", &r2)
            .unwrap();
        assert_eq!(turn2.answer, "recalled 7");
        let reloaded = app.get_brain_session(session.id).unwrap().unwrap();
        assert_eq!(reloaded.turns.len(), 2);
    }

    #[test]
    fn in_session_tool_call_runs_through_policy_then_answers() {
        let app = state();
        let session = app.create_brain_session().unwrap();
        // First reasoner pass requests a read-only tool; second pass answers.
        let pass = AtomicUsize::new(0);
        let reasoner = ScriptedReasoner::new(move |ctx| {
            if pass.fetch_add(1, Ordering::SeqCst) == 0 {
                BrainResponse {
                    answer: "checking".to_owned(),
                    tool_request: Some(ToolInvocation {
                        capability: "veox.status".to_owned(),
                        input: serde_json::json!({}),
                    }),
                    ..Default::default()
                }
            } else {
                // The tool result is now in context, so answer from it.
                assert_eq!(ctx.tool_results.len(), 1);
                BrainResponse {
                    answer: format!("status: {}", ctx.tool_results[0].status),
                    ..Default::default()
                }
            }
        });
        let turn = app
            .run_brain_turn(session.id, "is veox up", &reasoner)
            .unwrap();
        assert_eq!(turn.tool_calls.len(), 1);
        assert_eq!(turn.tool_calls[0].capability, "veox.status");
        assert!(turn.answer.starts_with("status:"));
    }

    #[test]
    fn high_risk_tool_request_is_denied_and_escalated() {
        let app = state();
        let session = app.create_brain_session().unwrap();
        let pass = AtomicUsize::new(0);
        let reasoner = ScriptedReasoner::new(move |_ctx| {
            if pass.fetch_add(1, Ordering::SeqCst) == 0 {
                BrainResponse {
                    answer: "running the workflow".to_owned(),
                    tool_request: Some(ToolInvocation {
                        capability: "zyal.run".to_owned(),
                        input: serde_json::json!({ "manifest": {} }),
                    }),
                    ..Default::default()
                }
            } else {
                BrainResponse {
                    answer: "that needs approval".to_owned(),
                    ..Default::default()
                }
            }
        });
        let turn = app
            .run_brain_turn(session.id, "run zyal", &reasoner)
            .unwrap();
        assert_eq!(turn.tool_calls.len(), 1);
        assert_eq!(turn.tool_calls[0].status, "denied");
        let escalations = app.tool_calls().unwrap();
        assert_eq!(escalations["escalations"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn react_loop_is_bounded() {
        let app = state();
        let session = app.create_brain_session().unwrap();
        // A reasoner that always asks for a tool must not loop unboundedly.
        let reasoner = ScriptedReasoner::new(|_ctx| BrainResponse {
            answer: "still working".to_owned(),
            tool_request: Some(ToolInvocation {
                capability: "veox.status".to_owned(),
                input: serde_json::json!({}),
            }),
            ..Default::default()
        });
        let turn = app.run_brain_turn(session.id, "loop", &reasoner).unwrap();
        assert_eq!(turn.tool_calls.len(), MAX_TOOL_STEPS);
    }
}
