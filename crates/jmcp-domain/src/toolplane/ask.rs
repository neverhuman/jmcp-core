use crate::Evidence;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::tool_call::ToolObservation;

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
