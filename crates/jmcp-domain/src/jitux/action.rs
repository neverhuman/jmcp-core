use serde::{Deserialize, Serialize};

use super::validation::JituxValidationError;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedAction {
    pub id: String,
    pub label: String,
    pub command: String,
    pub safety: ActionSafetyClass,
    pub ready: bool,
    pub requires_approval: bool,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_ref: Option<String>,
}

impl PreparedAction {
    pub fn validate_no_secret_material(&self) -> Result<(), JituxValidationError> {
        let fields = [
            self.id.as_str(),
            self.label.as_str(),
            self.command.as_str(),
            self.reason.as_str(),
        ];
        if fields.iter().any(|value| contains_secret_marker(value)) {
            return Err(JituxValidationError::SecretMaterial);
        }
        if let Some(preview_ref) = self.preview_ref.as_deref() {
            if contains_secret_marker(preview_ref) {
                return Err(JituxValidationError::SecretMaterial);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionSafetyClass {
    ReadOnly,
    BoundedAuto,
    ApprovalRequired,
    ManualOnly,
}

fn contains_secret_marker(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "authorization:",
        "bearer ",
        "token=",
        "api_key",
        "apikey",
        "password=",
        "secret=",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}
