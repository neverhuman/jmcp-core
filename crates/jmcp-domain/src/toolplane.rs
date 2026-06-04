use crate::{Evidence, HealthLevel, MemoryPromotionState};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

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

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    General,
    Code,
    Standards,
    Plan,
    Synthesis,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AskRequest {
    pub question: String,
    pub kind: Option<AskKind>,
    pub subject: Option<String>,
    pub context: Value,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskRoute {
    pub primary: String,
    pub alternates: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskResponse {
    pub id: Uuid,
    pub request: AskRequest,
    pub route: AskRoute,
    pub answer: String,
    pub confidence: String,
    pub observations: Vec<ToolObservation>,
    pub evidence: Vec<Evidence>,
    pub created_at: DateTime<Utc>,
}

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

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessStatus {
    Starting,
    Running,
    Idle,
    Stuck,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessObservation {
    pub id: Uuid,
    pub process_key: String,
    pub command: Option<String>,
    pub status: ProcessStatus,
    pub pty: Option<String>,
    pub stuck: bool,
    pub diagnostic_class: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}
