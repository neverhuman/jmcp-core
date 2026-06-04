use crate::Evidence;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::capability::RiskTier;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Draft,
    Ready,
    Executing,
    Completed,
    Cancelled,
    Failed,
    Denied,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStepStatus {
    Pending,
    Ready,
    Running,
    Completed,
    Blocked,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanNode {
    pub id: String,
    pub title: String,
    pub capability_id: Option<String>,
    pub risk_tier: RiskTier,
    pub status: PlanStepStatus,
    pub requires_approval: bool,
    pub depends_on: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanEdge {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanDAG {
    pub id: Uuid,
    pub title: String,
    pub objective: String,
    pub status: PlanStatus,
    pub risk_tier: RiskTier,
    pub nodes: Vec<PlanNode>,
    pub edges: Vec<PlanEdge>,
    pub evidence: Vec<Evidence>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlanRequest {
    pub title: String,
    pub objective: String,
    pub steps: Vec<String>,
    pub risk_tier: Option<RiskTier>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EscalationPacket {
    pub id: Uuid,
    pub title: String,
    pub reason: String,
    pub risk_tier: RiskTier,
    pub requested_approval: bool,
    pub rollback_plan: Option<String>,
    pub evidence: Vec<Evidence>,
    pub created_at: DateTime<Utc>,
}
