#[cfg(test)]
mod dispatch_tests;
#[cfg(test)]
mod tests;

mod approval_flow;
mod autonomous_actions;
mod control_plane;
mod control_plane_samples;
mod dispatch;
mod microtasks;
mod runtime_health;
mod toolplane;
mod zyal_manifests;

use jcp_core::{Envelope, LocalSigner};
use jmcp_attention::{AttentionPolicy, DefaultAttentionPolicy};
use jmcp_domain::{
    AdapterHealth, Approval, ApprovalChallenge, AttentionPacket, DomainError, Evidence,
    HealthLevel, IncidentRecord, JailgunRegistration, Lease, MemoryRecord, ReplayCheckpoint,
    ServiceCard, SystemStatus, WorkOrder,
};
use jmcp_store::{SqliteStore, StoreError, StoredEvent};
use runtime_health::{
    command_available, jailgun_health, jeryu_health, local_gpu_inventory_health,
    local_model_inventory_health, local_speech_inventory_health, microtask_planner_health,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use uuid::Uuid;

pub use approval_flow::{local_actor, telegram_actor, telegram_approver};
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

    pub fn submit_envelope(&self, envelope: Envelope) -> AppResult<WorkOrder> {
        envelope.validate()?;
        let signer = LocalSigner::load_or_create_default()?;
        envelope.verify_local_signature(&signer)?;
        let mut work_order = WorkOrder::submit(envelope.subject, envelope.kind, envelope.payload);
        work_order
            .attention
            .extend(self.policy.evaluate(&work_order));
        self.store
            .lock()
            .expect("store lock")
            .append_work_order("work_order.submitted", &work_order)?;
        Ok(work_order)
    }

    pub fn list_work_orders(&self) -> AppResult<Vec<WorkOrder>> {
        Ok(self.store.lock().expect("store lock").list_work_orders()?)
    }

    pub fn work_order(&self, id: Uuid) -> AppResult<Option<WorkOrder>> {
        Ok(self.store.lock().expect("store lock").get_work_order(id)?)
    }

    pub fn list_leases(&self) -> AppResult<Vec<Lease>> {
        Ok(self.store.lock().expect("store lock").list_leases()?)
    }

    pub fn list_approvals(&self) -> AppResult<Vec<Approval>> {
        Ok(self.store.lock().expect("store lock").list_approvals()?)
    }

    pub fn list_approval_challenges(&self) -> AppResult<Vec<ApprovalChallenge>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_approval_challenges()?)
    }

    pub fn list_evidence(&self) -> AppResult<Vec<Evidence>> {
        Ok(self.store.lock().expect("store lock").list_evidence()?)
    }

    pub fn attention_packets(&self) -> AppResult<Vec<AttentionPacket>> {
        self.attention_inbox()
    }

    pub fn list_adapter_health(&self) -> AppResult<Vec<AdapterHealth>> {
        let mut health = self
            .store
            .lock()
            .expect("store lock")
            .list_adapter_health()?;
        for detected in [
            jeryu_health(),
            self.jailgun_adapter_health(),
            microtask_planner_health(),
            local_gpu_inventory_health(),
            local_model_inventory_health(),
            local_speech_inventory_health(),
        ] {
            if !health.iter().any(|item| item.name == detected.name) {
                health.push(detected);
            }
        }
        Ok(health)
    }

    pub fn jailgun_registration(&self) -> AppResult<Option<JailgunRegistration>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .jailgun_registration()?)
    }

    pub fn record_jailgun_registration(&self, registration: &JailgunRegistration) -> AppResult<()> {
        self.store
            .lock()
            .expect("store lock")
            .record_jailgun_registration(registration)?;
        Ok(())
    }

    pub fn jailgun_adapter_health(&self) -> AdapterHealth {
        match self.jailgun_registration() {
            Ok(Some(registration)) => AdapterHealth {
                name: "jailgun".to_owned(),
                health: if !registration.token_present {
                    HealthLevel::Blocked
                } else if registration.mcp_reachable {
                    HealthLevel::Nominal
                } else {
                    HealthLevel::Degraded
                },
                endpoint: Some(registration.endpoint.clone()),
                detail: registration
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "Jailgun registration is persisted".to_owned()),
                checked_at: registration.last_checked_at,
            },
            _ => jailgun_health(),
        }
    }

    pub fn list_effects(&self) -> AppResult<Value> {
        Ok(json!(self
            .store
            .lock()
            .expect("store lock")
            .list_effects()?))
    }

    pub fn service_cards(&self) -> Vec<ServiceCard> {
        vec![
            ServiceCard {
                name: "jmcpd".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jmcp/*".to_owned()],
                capabilities: vec!["work-orders".to_owned(), "replay".to_owned()],
            },
            ServiceCard {
                name: "jmcp.microtask-planner".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/microtasks/*".to_owned(), "*/jmcp/*".to_owned()],
                capabilities: vec![
                    "microtask-catalog".to_owned(),
                    "queue-signed-work-orders".to_owned(),
                ],
            },
            ServiceCard {
                name: "jankurai".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jankurai/*".to_owned()],
                capabilities: vec!["local-cli".to_owned()],
            },
            ServiceCard {
                name: "jeryu".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jeryu/*".to_owned()],
                capabilities: vec!["health".to_owned(), "status".to_owned()],
            },
            ServiceCard {
                name: "jailgun".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jailgun/*".to_owned()],
                capabilities: vec![
                    "bounded-chatgpt-capture".to_owned(),
                    "run-agent".to_owned(),
                    "review-packet".to_owned(),
                ],
            },
            ServiceCard {
                name: "jekko".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jekko/*".to_owned()],
                capabilities: vec!["headless".to_owned()],
            },
            ServiceCard {
                name: "local-model-inventory".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jekko/local-model-*".to_owned()],
                capabilities: vec![
                    "model-root-inventory".to_owned(),
                    "gpu-inventory".to_owned(),
                ],
            },
            ServiceCard {
                name: "local-speech-inventory".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jekko/local-speech-*".to_owned()],
                capabilities: vec!["asr-inventory".to_owned(), "tts-inventory".to_owned()],
            },
        ]
    }

    pub fn systems(&self) -> Vec<SystemStatus> {
        let jeryu = jeryu_health();
        let jailgun = self.jailgun_adapter_health();
        let gpu = local_gpu_inventory_health();
        let model = local_model_inventory_health();
        let speech = local_speech_inventory_health();
        vec![
            SystemStatus {
                name: "jmcpd".to_owned(),
                role: "authority kernel".to_owned(),
                health: HealthLevel::Nominal,
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: "local".to_owned(),
            },
            SystemStatus {
                name: "jmcp.microtask-planner".to_owned(),
                role: "microtask catalog and queue planner".to_owned(),
                health: HealthLevel::Nominal,
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: "queue-only".to_owned(),
            },
            SystemStatus {
                name: "jeryu".to_owned(),
                role: "evidence runner".to_owned(),
                health: jeryu.health,
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: match jeryu.endpoint {
                    Some(endpoint) => endpoint,
                    None => "absent".to_owned(),
                },
            },
            SystemStatus {
                name: "jankurai".to_owned(),
                role: "standards memory".to_owned(),
                health: command_available("jankurai"),
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: "local-cli".to_owned(),
            },
            SystemStatus {
                name: "jailgun".to_owned(),
                role: "bounded ChatGPT capture".to_owned(),
                health: jailgun.health,
                jcp: "adapter".to_owned(),
                latency: match jailgun.endpoint {
                    Some(endpoint) => endpoint,
                    None => "not configured".to_owned(),
                },
            },
            SystemStatus {
                name: "jekko".to_owned(),
                role: "headless worker".to_owned(),
                health: command_available("jekko"),
                jcp: "adapter".to_owned(),
                latency: "disabled unless configured".to_owned(),
            },
            SystemStatus {
                name: "local-gpu".to_owned(),
                role: "GPU inventory".to_owned(),
                health: gpu.health,
                jcp: "inventory".to_owned(),
                latency: gpu.detail,
            },
            SystemStatus {
                name: "local-models".to_owned(),
                role: "local model root inventory".to_owned(),
                health: model.health,
                jcp: "inventory".to_owned(),
                latency: model.detail,
            },
            SystemStatus {
                name: "local-speech".to_owned(),
                role: "ASR/TTS inventory".to_owned(),
                health: speech.health,
                jcp: "inventory".to_owned(),
                latency: speech.detail,
            },
        ]
    }

    pub fn replay_summary(&self) -> AppResult<Value> {
        let store = self.store.lock().expect("store lock");
        Ok(json!({
            "events": store.event_count()?,
            "checkpoints": store.list_replay_checkpoints()?,
            "replayed_work_orders": store.replay_work_orders()?.len(),
            "side_effects_reissued": false,
        }))
    }

    pub fn replay_from_events(&self) -> AppResult<ReplayCheckpoint> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .rebuild_work_order_projection_from_events()?)
    }

    pub fn event_watermark(&self) -> AppResult<i64> {
        Ok(self.store.lock().expect("store lock").event_watermark()?)
    }

    pub fn events_after(&self, after: i64) -> AppResult<Vec<StoredEvent>> {
        Ok(self.store.lock().expect("store lock").events_after(after)?)
    }

    pub fn incidents(&self) -> AppResult<Vec<IncidentRecord>> {
        self.incident_records()
    }

    pub fn memory_proposals(&self) -> AppResult<Vec<MemoryRecord>> {
        self.memory_records()
    }
}
