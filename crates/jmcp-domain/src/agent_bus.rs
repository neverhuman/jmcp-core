//! Topic schema for the live agent-monitoring bus.
//!
//! Every active agent or CLI run taps its terminal and process lifecycle onto a
//! single ordered stream of [`AgentBusEvent`]s. The shape — `{agent_id, run_id,
//! seq, emitted_at, kind}` — is the contract shared by the in-process bus, the
//! `/agents/{id}/stream` websocket, the rules engine, and (later) a
//! Kafka-compatible streaming backend (declared in `agent/boundaries.toml`).
//! `kind` carries the four payload variants that flow over
//! the bus: terminal chunks, process-lifecycle transitions, tool calls, and a
//! reference to a captured voice turn (so Phase-D capture can ride this bus).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Which terminal stream a [`AgentEventKind::TtyChunk`] came from.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TtyStream {
    /// Standard output.
    Stdout,
    /// Standard error.
    Stderr,
}

/// A process-lifecycle transition for a tapped agent run.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessLifecycle {
    /// The process was spawned.
    Started,
    /// The process exited (see `exit_code` on the event payload).
    Exited,
}

/// The payload variants that flow over the agent bus.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEventKind {
    /// One redacted, escape-stripped line of terminal output.
    TtyChunk {
        /// The originating terminal stream.
        stream: TtyStream,
        /// The sanitized line text (ANSI stripped, secrets redacted).
        text: String,
    },
    /// A process-lifecycle transition.
    ProcessState {
        /// The lifecycle transition.
        state: ProcessLifecycle,
        /// The exit code when `state` is [`ProcessLifecycle::Exited`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
    },
    /// A tool/capability call observed for this agent.
    ToolCall {
        /// The capability id that was invoked.
        capability: String,
        /// The terminal status of the call (e.g. `completed`, `denied`).
        status: String,
    },
    /// A reference to a captured voice turn (joins the Phase-D voice ledger).
    Voice {
        /// The voicelab audio id for the captured turn.
        audio_id: String,
    },
}

/// One ordered event on the live agent-monitoring bus.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentBusEvent {
    /// Stable identity of the agent (the websocket subscription key).
    pub agent_id: String,
    /// Identity of this particular run of the agent.
    pub run_id: String,
    /// Per-agent monotonic sequence number assigned by the bus on publish.
    pub seq: u64,
    /// When the bus accepted the event.
    pub emitted_at: DateTime<Utc>,
    /// The payload.
    pub kind: AgentEventKind,
}

impl AgentBusEvent {
    /// Build an event with `seq` left at zero; the bus stamps the real sequence
    /// number and timestamp on publish.
    pub fn new(
        agent_id: impl Into<String>,
        run_id: impl Into<String>,
        kind: AgentEventKind,
    ) -> Self {
        Self {
            agent_id: agent_id.into(),
            run_id: run_id.into(),
            seq: 0,
            emitted_at: Utc::now(),
            kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tty_chunk_round_trips_through_json() {
        let event = AgentBusEvent::new(
            "agent-1",
            "run-1",
            AgentEventKind::TtyChunk {
                stream: TtyStream::Stdout,
                text: "hello".to_owned(),
            },
        );
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("\"agentId\":\"agent-1\""));
        assert!(json.contains("\"type\":\"tty_chunk\""));
        let parsed: AgentBusEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, event);
    }

    #[test]
    fn exited_state_omits_code_when_absent() {
        let event = AgentBusEvent::new(
            "agent-1",
            "run-1",
            AgentEventKind::ProcessState {
                state: ProcessLifecycle::Started,
                exit_code: None,
            },
        );
        let json = serde_json::to_string(&event).unwrap();
        assert!(!json.contains("exit_code"));
        assert!(json.contains("\"state\":\"started\""));
    }
}
