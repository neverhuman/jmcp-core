use crate::HealthLevel;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlPlaneSummary {
    pub generated_at: DateTime<Utc>,
    pub event_watermark: i64,
    pub event_bus: ControlPlaneEventBusStatus,
    pub repos: Vec<RepoControlStatus>,
    pub active_workcells: Vec<WorkcellStatus>,
    pub audit_lanes: Vec<AuditLaneStatus>,
    pub policy: PersistencePolicyStatus,
    pub versioning: VersionAutomationStatus,
    pub streams: Vec<SessionStreamStatus>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlPlaneEventBusStatus {
    pub append_only: bool,
    pub stream_url: String,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoControlStatus {
    pub name: String,
    pub health: HealthLevel,
    pub current_version: String,
    pub last_successful_main_ci: Option<String>,
    pub last_binary: Option<String>,
    pub last_tests: Option<String>,
    pub latest_changed_files: Vec<String>,
    pub active_workcells: usize,
    pub overdue_activity: bool,
    pub stuck_activity: bool,
    pub failing_audit: bool,
    pub audit_reason: Option<String>,
    pub rerun_command: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkcellStatus {
    pub id: String,
    pub repo: String,
    pub agent: String,
    pub task: String,
    pub status: String,
    pub allowed_slice: Vec<String>,
    pub persistence: String,
    pub pty: String,
    pub updated_at: DateTime<Utc>,
    pub overdue: bool,
    pub stuck: bool,
    pub rerun_command: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLaneStatus {
    pub repo: String,
    pub lane: String,
    pub health: HealthLevel,
    pub reason: String,
    pub latest_evidence: Option<String>,
    pub rerun_command: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistencePolicyStatus {
    pub sandbox_required: bool,
    pub direct_persistence_allowed: bool,
    pub pr_export_required: bool,
    pub pty_default: String,
    pub finding_count: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionAutomationStatus {
    pub current: String,
    pub recommended: String,
    pub impact: String,
    pub reason: String,
    pub release_compatible: bool,
    pub rollback_compatible: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStreamStatus {
    pub name: String,
    pub url: String,
    pub stdout_stderr: bool,
    pub pty_input: bool,
    pub interactive_only: bool,
}
