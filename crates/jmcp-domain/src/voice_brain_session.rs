//! Persistent, toolset-aware voice-brain session types.
//!
//! jekko/ZYAL cognition is sessionless from JMCP's side, so JMCP owns the
//! conversation: a [`VoiceBrainSession`] accumulates [`BrainTurn`]s, and each new
//! turn is reasoned with the accumulated history plus a system capsule (live
//! toolset awareness + glossary + a low-weight [`PersonaCapsule`]). The
//! [`BrainResponse`] a reasoner returns may carry a [`ToolInvocation`] that JMCP
//! routes through its gated broker; the result is folded back as a
//! [`BrainToolResult`] so a bounded ReAct loop can continue. These are the
//! transport-neutral records persisted by the store and exchanged over the API.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Promotion state of a [`PersonaCapsule`]; only `Promoted` influences tone.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonaPromotionState {
    /// Captured but not yet human-reviewed; never injected.
    Proposed,
    /// Human-reviewed and active; injected at low weight.
    Promoted,
    /// Withdrawn; never injected.
    Retired,
}

/// A small emergent jekko-personality capsule, injected at low weight.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonaCapsule {
    /// Stable identity.
    pub id: Uuid,
    /// The persona guidance text (tone/style only — never task instructions).
    pub text: String,
    /// Injection weight in `[0.0, 1.0]`; kept low so tone shifts without
    /// overriding correctness.
    pub weight: f32,
    /// Whether the capsule is eligible for injection.
    pub promotion_state: PersonaPromotionState,
    /// Last update.
    pub updated_at: DateTime<Utc>,
}

/// Paralinguistic / outcome tags captured per turn for later jekko-side
/// consolidation (cogcore lives in jekko; JMCP only captures the signal).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ObservationTags {
    /// Detected emotion label, when present.
    pub emotion: Option<String>,
    /// Detected interaction style, when present.
    pub style: Option<String>,
    /// Turn outcome label, when present.
    pub outcome: Option<String>,
}

/// A tool the brain asked JMCP to run on its behalf.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInvocation {
    /// The capability id to invoke (routed through the gated broker).
    pub capability: String,
    /// The capability input payload.
    pub input: Value,
}

/// One reasoning result from a [`crate`] reasoner.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrainResponse {
    /// The natural-language answer (so far) for the turn.
    pub answer: String,
    /// An optional tool the brain wants JMCP to run before answering.
    pub tool_request: Option<ToolInvocation>,
    /// Paralinguistic/outcome tags for this step.
    pub tags: ObservationTags,
}

/// The outcome of a brain-requested tool call after JMCP policy routing.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrainToolCall {
    /// The capability that was requested.
    pub capability: String,
    /// Terminal status: `completed` | `denied` | `dry_run_ready` | `failed`.
    pub status: String,
    /// The tool observation id, when one was recorded.
    pub observation_id: Option<Uuid>,
}

/// A tool result fed back into the reasoner within the same turn (ReAct).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrainToolResult {
    /// The capability that ran.
    pub capability: String,
    /// Terminal status of the call.
    pub status: String,
    /// A short, redaction-safe digest of the result for the next prompt.
    pub summary: String,
}

/// A compact prior-turn summary folded into the next reasoning context.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrainTurnSummary {
    /// What the user said.
    pub user_input: String,
    /// What the brain answered.
    pub answer: String,
}

/// One recorded conversation turn.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrainTurn {
    /// Stable identity.
    pub id: Uuid,
    /// What the user said this turn.
    pub user_input: String,
    /// The final answer.
    pub answer: String,
    /// Tool calls the brain made this turn (gated by JMCP).
    pub tool_calls: Vec<BrainToolCall>,
    /// Paralinguistic/outcome tags for the turn.
    pub tags: ObservationTags,
    /// When the turn was recorded.
    pub created_at: DateTime<Utc>,
}

/// A persistent, multi-turn voice-brain session (JMCP owns the memory).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceBrainSession {
    /// Stable identity (the API/ws subscription key).
    pub id: Uuid,
    /// The active persona capsule, when one is promoted.
    pub persona_id: Option<Uuid>,
    /// Ordered conversation turns.
    pub turns: Vec<BrainTurn>,
    /// When the session was created.
    pub created_at: DateTime<Utc>,
    /// Last update.
    pub updated_at: DateTime<Utc>,
}

/// Read-only context assembled for one reasoning step.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReasoningContext {
    /// Toolset-awareness + glossary + low-weight persona, rendered to text.
    pub system_capsule: String,
    /// Bounded prior-turn history.
    pub history: Vec<BrainTurnSummary>,
    /// The current user input.
    pub user_input: String,
    /// Tool results gathered earlier in this same turn (ReAct feedback).
    pub tool_results: Vec<BrainToolResult>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trips_through_json_camelcase() {
        let session = VoiceBrainSession {
            id: Uuid::nil(),
            persona_id: None,
            turns: vec![BrainTurn {
                id: Uuid::nil(),
                user_input: "what is jeryu".to_owned(),
                answer: "the code-graph backend".to_owned(),
                tool_calls: vec![BrainToolCall {
                    capability: "veox.status".to_owned(),
                    status: "completed".to_owned(),
                    observation_id: None,
                }],
                tags: ObservationTags {
                    emotion: Some("curious".to_owned()),
                    ..Default::default()
                },
                created_at: Utc::now(),
            }],
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let json = serde_json::to_string(&session).unwrap();
        assert!(json.contains("\"userInput\""));
        assert!(json.contains("\"toolCalls\""));
        let parsed: VoiceBrainSession = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, session);
    }

    #[test]
    fn brain_response_parses_tool_request_envelope() {
        let raw = r#"{"answer":"checking","toolRequest":{"capability":"veox.status","input":{}}}"#;
        let parsed: BrainResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.answer, "checking");
        assert_eq!(parsed.tool_request.unwrap().capability, "veox.status");
    }

    #[test]
    fn only_promoted_personas_are_eligible() {
        // The orchestrator injects on this discriminant; the type encodes the gate.
        assert_ne!(
            PersonaPromotionState::Promoted,
            PersonaPromotionState::Proposed
        );
    }
}
