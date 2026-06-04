use crate::{Evidence, MemoryPromotionState};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MemoryQuery {
    pub query: String,
    pub scope: Option<String>,
    pub states: Vec<MemoryPromotionState>,
    pub limit: Option<usize>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryProposalStatus {
    Proposed,
    Accepted,
    Rejected,
    Quarantined,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryProposal {
    pub id: Uuid,
    pub lesson: String,
    pub scope: String,
    pub source_evidence: Vec<Evidence>,
    pub status: MemoryProposalStatus,
    pub zyal_memory_kind: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MemoryQuarantineRequest {
    pub diagnostic_class: String,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryQuarantineRecord {
    pub id: Uuid,
    pub memory_id: Uuid,
    pub diagnostic_class: String,
    pub evidence: Vec<Evidence>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryContextItem {
    pub id: Uuid,
    pub lesson: String,
    pub scope: String,
    pub source_evidence: Vec<Evidence>,
    pub freshness: String,
    pub state: MemoryPromotionState,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryContextPack {
    pub id: Uuid,
    pub query: MemoryQuery,
    pub memories: Vec<MemoryContextItem>,
    pub evidence: Vec<Evidence>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryMaintenanceReport {
    pub id: Uuid,
    pub expired: Vec<Uuid>,
    pub evidence: Vec<Evidence>,
    pub created_at: DateTime<Utc>,
}
