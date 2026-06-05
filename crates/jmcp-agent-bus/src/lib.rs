//! The live agent-monitoring bus.
//!
//! Active agents and CLI runs tap their terminal and process lifecycle onto an
//! ordered stream of [`AgentBusEvent`]s (the contract lives in
//! `jmcp_domain::agent_bus`). [`EventBus`] is the transport seam: the default
//! [`InMemoryBus`] is a zero-dependency in-process fan-out used everywhere
//! offline and in tests, and is the same trait a Kafka-compatible streaming
//! backend plugs into (kept behind generated event contracts per
//! `agent/boundaries.toml`). [`AgentTap`] wraps a subprocess and publishes
//! sanitized output; [`RulesEngine`](rules::RulesEngine) turns event patterns
//! into escalations.

mod bus;
pub mod rules;
mod sanitize;
mod tap;

pub use bus::{AgentSummary, EventBus, InMemoryBus};
pub use rules::{Rule, RuleHit, RuleTrigger, RulesEngine};
pub use sanitize::{redact_secrets, strip_ansi, REDACTION_MARKER};
pub use tap::{tap_command, TapReport};

pub use jmcp_domain::agent_bus::{AgentBusEvent, AgentEventKind, ProcessLifecycle, TtyStream};
