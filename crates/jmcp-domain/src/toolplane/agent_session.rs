use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSessionStatus {
    Starting,
    Running,
    Idle,
    Waiting,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub id: Uuid,
    pub session_key: String,
    pub provider: String,
    pub subject: Option<String>,
    pub status: AgentSessionStatus,
    pub process_key: Option<String>,
    pub stream_uri: Option<String>,
    pub metadata: Value,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionFrame {
    pub id: Uuid,
    pub session_id: Uuid,
    pub seq: i64,
    pub stream: String,
    pub text: String,
    pub redacted: bool,
    pub metadata: Value,
    pub observed_at: DateTime<Utc>,
}
