#[cfg(test)]
mod dispatch_tests;
#[cfg(test)]
mod replay_roundtrip_tests;
#[cfg(test)]
mod secret_env_test_support;
#[cfg(test)]
mod secret_persistence_tests;
#[cfg(test)]
mod secret_redaction_tests;
#[cfg(test)]
mod tests;

mod agent_bus_escalation;
mod approval_flow;
mod autonomous_actions;
mod brain_capsule;
mod brain_loop;
mod brain_persona;
mod brain_reasoner;
mod control_plane;
mod control_plane_samples;
mod dispatch;
mod microtasks;
mod runtime_health;
mod state_records;
mod state_runtime;
mod toolplane;
mod toolplane_effects;
mod voice_brain;
mod voice_brain_session;
mod zyal_manifests;

use jmcp_attention::{AttentionPolicy, DefaultAttentionPolicy};
use jmcp_domain::{Approval, ApprovalChallenge, DomainError, WorkOrder};
use jmcp_store::{SqliteStore, StoreError};
use serde::Serialize;
use std::fmt;
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[cfg(test)]
use jcp_core::{Envelope, LocalSigner};

pub use approval_flow::{local_actor, telegram_actor, telegram_approver};
pub use brain_loop::{LatencyLedger, LoopEvent, VoiceBrainLoop, VoiceInput};
pub use brain_reasoner::{BrainReasoner, JekkoReasoner, ScriptedReasoner};
pub use control_plane_samples::{
    attention_inbox_sample, incident_records_sample, inventory_cards_sample, memory_records_sample,
    promotion_decisions_sample, voice_sessions_sample,
};
pub use dispatch::{DispatchReport, MicrotaskExecutor};

#[derive(Debug, Error)]
pub enum AppError {
    #[error("JCP core error: {0}")]
    Core(#[from] jcp_core::CoreError),
    #[error("signer IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("domain error: {0}")]
    Domain(#[from] DomainError),
    #[error("application state unavailable: {0}")]
    State(String),
}

pub type AppResult<T> = std::result::Result<T, AppError>;

#[derive(Clone, Debug, Serialize)]
pub struct CreatedApprovalChallenge {
    pub challenge: ApprovalChallenge,
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ApprovalDecisionOutcome {
    pub challenge: ApprovalChallenge,
    pub approval: Approval,
    pub work_order: WorkOrder,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ApprovalDecisionError {
    UnknownToken,
    Expired,
    AlreadyUsed,
    WrongApprover,
    UnavailableState(String),
}

impl fmt::Display for ApprovalDecisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownToken => write!(f, "unknown approval token"),
            Self::Expired => write!(f, "approval token expired"),
            Self::AlreadyUsed => write!(f, "approval token already used"),
            Self::WrongApprover => write!(f, "wrong approver for approval token"),
            Self::UnavailableState(message) => write!(f, "approval state unavailable: {message}"),
        }
    }
}

impl std::error::Error for ApprovalDecisionError {}

#[derive(Clone)]
pub struct AppState {
    store: Arc<Mutex<SqliteStore>>,
    policy: Arc<dyn AttentionPolicy>,
    runtime: Arc<dyn jmcp_broker::ToolRuntime>,
}

impl AppState {
    pub fn new(store: SqliteStore) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            policy: Arc::new(DefaultAttentionPolicy),
            runtime: Arc::new(toolplane::default_jeryu_mcp_runtime()),
        }
    }

    /// Override the injected MCP [`jmcp_broker::ToolRuntime`]. Tests inject a
    /// canned runtime so the broker wiring is exercised offline; production keeps
    /// the loopback jeryu-mcp default minted in [`AppState::new`].
    pub fn with_runtime(mut self, runtime: Arc<dyn jmcp_broker::ToolRuntime>) -> Self {
        self.runtime = runtime;
        self
    }
}
