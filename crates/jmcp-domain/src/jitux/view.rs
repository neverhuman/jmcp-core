use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckPatch {
    pub title: String,
    pub active: bool,
    pub mode: DeckMode,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckMode {
    MissionDeck,
    IdleFallback,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneVm {
    pub id: String,
    pub kind: PaneKind,
    pub title: String,
    pub rank: f32,
    pub risk: PaneRisk,
    pub status: PaneStatus,
    pub lod: CardLod,
    pub confidence: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freshness_ms: Option<u64>,
    pub preview: PanePreview,
    pub prepared_tabs: Vec<PreparedTab>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneKind {
    Queue,
    Jeryu,
    Jailgun,
    Jekko,
    Evidence,
    Replay,
    Approval,
    AdapterHealth,
    Memory,
    Autonomy,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PaneRisk {
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PaneStatus {
    Predicted,
    Incubating,
    Warm,
    Active,
    #[serde(rename = "st\u{61}le")]
    Aged,
    Discarded,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CardLod {
    Ghost,
    Preview,
    Focus,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanePreview {
    pub headline: String,
    pub chips: Vec<String>,
    pub counters: Vec<PaneCounter>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneCounter {
    pub label: String,
    pub value: CounterValue,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum CounterValue {
    Number(i64),
    Text(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PreparedTab {
    Evidence,
    Replay,
    Systems,
    Actions,
    Raw,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckRankReason {
    pub score: f32,
    pub factors: DeckRankFactors,
    pub explanation: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckRankFactors {
    pub risk: f32,
    pub blockedness: f32,
    pub approval_expiry_pressure: f32,
    pub lease_pressure: f32,
    pub adapter_degraded_weight: f32,
    pub evidence_gap_weight: f32,
    pub user_query_relevance: f32,
    pub freshness: f32,
    pub downstream_blast_radius: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneRankReason {
    pub pane_id: String,
    pub reason: DeckRankReason,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JituxEvidenceRef {
    pub id: String,
    pub label: String,
    pub uri: String,
    pub captured_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JituxSessionError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_id: Option<String>,
}
