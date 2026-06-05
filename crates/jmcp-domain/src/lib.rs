use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub mod agent_bus;
mod approvals;
mod control;
mod errors;
mod jitux;
mod toolplane;
mod voice_brain;
mod voice_brain_session;
mod work_order;

#[cfg(test)]
mod jitux_tests;
#[cfg(test)]
mod tests;

pub use agent_bus::*;
pub use control::*;
pub use errors::*;
pub use jitux::*;
pub use toolplane::*;
pub use voice_brain::*;
pub use voice_brain_session::*;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum WorkOrderStatus {
    Submitted,
    Leased,
    AwaitingApproval,
    Approved,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WorkOrder {
    pub id: Uuid,
    pub subject: String,
    pub task: Task,
    pub status: WorkOrderStatus,
    pub evidence: Vec<Evidence>,
    pub attention: Vec<Attention>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Task {
    pub kind: String,
    pub payload: Value,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Lease {
    pub work_order_id: Uuid,
    pub holder: String,
    pub expires_at: DateTime<Utc>,
}

impl Lease {
    pub fn validate_for(&self, work_order_id: Uuid, holder: &str) -> Result<(), DomainError> {
        if self.work_order_id != work_order_id {
            return Err(DomainError::lease_wrong_work_order());
        }
        if self.holder != holder {
            return Err(DomainError::lease_holder_mismatch());
        }
        if self.expires_at < Utc::now() {
            return Err(DomainError::lease_expired());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Approval {
    pub work_order_id: Uuid,
    pub approver: String,
    pub expires_at: DateTime<Utc>,
    pub decision: Option<ApprovalDecision>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ApprovalDecision {
    Approved,
    Rejected,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalChannel {
    Local,
    Telegram,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalChallengeState {
    Pending,
    Approved,
    Rejected,
    Expired,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ApprovalChallenge {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub approver: String,
    pub channel: ApprovalChannel,
    pub target_user_id: Option<i64>,
    pub target_chat_id: Option<i64>,
    pub token_hash: String,
    pub expires_at: DateTime<Utc>,
    pub state: ApprovalChallengeState,
    pub decision: Option<ApprovalDecision>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovalActor {
    pub approver: String,
    pub telegram_user_id: Option<i64>,
    pub telegram_chat_id: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Evidence {
    pub kind: String,
    pub uri: String,
    pub captured_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Attention {
    pub level: AttentionLevel,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AttentionLevel {
    Info,
    Warn,
    Page,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ServiceCard {
    pub name: String,
    pub version: String,
    pub subjects: Vec<String>,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HealthLevel {
    Nominal,
    Watch,
    Degraded,
    Blocked,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SystemStatus {
    pub name: String,
    pub role: String,
    pub health: HealthLevel,
    pub jcp: String,
    pub latency: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AdapterHealth {
    pub name: String,
    pub health: HealthLevel,
    pub endpoint: Option<String>,
    pub detail: String,
    pub checked_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectStatus {
    Pending,
    Applied,
    Failed,
    Replayed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EffectLedgerEntry {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub lease_holder: String,
    pub effect_kind: String,
    pub status: EffectStatus,
    pub evidence_uri: Option<String>,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReplayCheckpoint {
    pub id: Uuid,
    pub last_event_id: i64,
    pub rebuilt_work_orders: usize,
    pub side_effects_reissued: bool,
    pub created_at: DateTime<Utc>,
}
