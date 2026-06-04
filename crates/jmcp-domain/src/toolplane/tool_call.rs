use crate::Evidence;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::capability::RiskTier;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallMode {
    DryRun,
    Invoke,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallStatus {
    Planned,
    DryRunReady,
    Completed,
    Denied,
    Quarantined,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolCallRequest {
    pub input: Value,
    pub reason: Option<String>,
    pub lease_holder: Option<String>,
    pub idempotency_key: Option<String>,
    pub approval_work_order_id: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallPlan {
    pub id: Uuid,
    pub capability_id: String,
    pub mode: ToolCallMode,
    pub input: Value,
    pub risk_tier: RiskTier,
    pub requires_approval: bool,
    pub lease_required: bool,
    pub replay_safe: bool,
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_node_id: Option<String>,
    pub status: ToolCallStatus,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolObservation {
    pub id: Uuid,
    pub call_id: Uuid,
    pub capability_id: String,
    pub mode: ToolCallMode,
    pub status: ToolCallStatus,
    pub output: Value,
    pub evidence: Vec<Evidence>,
    pub redacted: bool,
    pub replay_safe: bool,
    pub diagnostic_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_node_id: Option<String>,
    pub observed_at: DateTime<Utc>,
}
