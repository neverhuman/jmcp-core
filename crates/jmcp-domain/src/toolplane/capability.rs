use crate::HealthLevel;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskTier {
    R0,
    R1,
    R2,
    R3,
    R4,
    R5,
}

impl RiskTier {
    pub fn requires_lease(self) -> bool {
        self >= Self::R2
    }

    pub fn requires_approval_gate(self) -> bool {
        self >= Self::R3
    }

    pub fn requires_explicit_human_approval(self) -> bool {
        self >= Self::R4
    }

    pub fn auto_allowed(self) -> bool {
        self <= Self::R1
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityTransport {
    Internal,
    Rest,
    Mcp,
    Cli,
    Pty,
    Workflow,
    Filesystem,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityAuth {
    None,
    LocalConfig,
    EnvironmentSecret,
    ExternalToken,
    HumanApproval,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SideEffectClass {
    None,
    ReadOnly,
    Scratch,
    RepoMutation,
    ExternalMutation,
    PrivilegedMutation,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EscalationRequirement {
    pub lease_required: bool,
    pub approval_required: bool,
    pub explicit_human_approval: bool,
    pub budget_required: bool,
    pub proof_required: bool,
    pub rollback_required: bool,
}

impl EscalationRequirement {
    pub fn for_risk(risk_tier: RiskTier) -> Self {
        Self {
            lease_required: risk_tier.requires_lease(),
            approval_required: risk_tier.requires_approval_gate(),
            explicit_human_approval: risk_tier.requires_explicit_human_approval(),
            budget_required: risk_tier >= RiskTier::R1,
            proof_required: risk_tier >= RiskTier::R3,
            rollback_required: risk_tier >= RiskTier::R4,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityExample {
    pub label: String,
    pub input: Value,
    pub expected_evidence: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityCard {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub provider: String,
    pub description: String,
    pub transport: CapabilityTransport,
    pub risk_tier: RiskTier,
    pub schema: Value,
    pub cost: String,
    pub latency: String,
    pub health: HealthLevel,
    pub auth: CapabilityAuth,
    pub side_effects: SideEffectClass,
    pub escalation: EscalationRequirement,
    pub examples: Vec<CapabilityExample>,
    pub source: String,
    pub updated_at: DateTime<Utc>,
}
