use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VoiceTurnRequest {
    pub transcript: String,
    pub subject: Option<String>,
    pub context: Value,
    pub raw_audio_hash: Option<String>,
    pub audio_opt_in: bool,
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTurnCorrection {
    pub corrected_transcript: String,
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTurnRecord {
    pub id: Uuid,
    pub transcript: String,
    pub corrected_transcript: Option<String>,
    pub subject: Option<String>,
    pub route: String,
    pub answer: String,
    pub ask_response_id: Option<Uuid>,
    pub raw_audio_hash: Option<String>,
    pub audio_opt_in: bool,
    pub labels: Vec<String>,
    pub latency_ms: u64,
    pub outcome: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceLexiconEntry {
    pub id: Uuid,
    pub term: String,
    pub aliases: Vec<String>,
    pub pronunciations: Vec<String>,
    pub prompt_hint: String,
    pub weight: f32,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FineTuneAdapterKind {
    AsrPersonalization,
    SpeechProsody,
    ReasonerRouting,
    TtsStyle,
    Experimental,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FineTuneCandidate {
    pub id: Uuid,
    pub source_turn_id: Option<Uuid>,
    pub adapter_kind: FineTuneAdapterKind,
    pub input: Value,
    pub output: Value,
    pub labels: Vec<String>,
    pub consent: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetManifest {
    pub id: Uuid,
    pub adapter_kind: FineTuneAdapterKind,
    pub split_strategy: String,
    pub train_count: usize,
    pub dev_count: usize,
    pub test_count: usize,
    pub benchmark_minutes: Option<f32>,
    pub export_uri: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluationRun {
    pub id: Uuid,
    pub model_adapter_version_id: Option<Uuid>,
    pub dataset_manifest_id: Option<Uuid>,
    pub metrics: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAdapterVersion {
    pub id: Uuid,
    pub adapter_kind: FineTuneAdapterKind,
    pub version: String,
    pub base_model: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
}
