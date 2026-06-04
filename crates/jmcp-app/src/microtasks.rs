use jcp_core::LocalSigner;
use jmcp_domain::{MicrotaskCard, MicrotaskOverrides, WorkOrder};

use crate::{autonomous_actions::validate_autonomous_action_id, AppResult, AppState};

mod catalog;
mod input_selection;
mod submission;

use catalog::{microtask_by_id, microtask_card, MICROTASKS};
use submission::signed_microtask_envelope;

pub(crate) use catalog::MICROTASK_COUNT;

impl AppState {
    pub fn list_microtasks(&self) -> AppResult<Vec<MicrotaskCard>> {
        Ok(MICROTASKS.iter().map(microtask_card).collect())
    }

    pub fn submit_microtask(
        &self,
        id: &str,
        overrides: MicrotaskOverrides,
    ) -> AppResult<WorkOrder> {
        let definition = microtask_by_id(id)?;
        let signer = LocalSigner::load_or_create_default()?;
        let envelope = signed_microtask_envelope(definition, overrides, None, &signer)?;
        self.submit_envelope(envelope)
    }

    pub fn queue_autonomous_action_microtasks(
        &self,
        action_id: &str,
        overrides: MicrotaskOverrides,
    ) -> AppResult<Vec<WorkOrder>> {
        validate_autonomous_action_id(action_id)?;
        let signer = LocalSigner::load_or_create_default()?;
        let envelopes = MICROTASKS
            .iter()
            .map(|definition| {
                signed_microtask_envelope(definition, overrides.clone(), Some(action_id), &signer)
            })
            .collect::<AppResult<Vec<_>>>()?;

        envelopes
            .into_iter()
            .map(|envelope| self.submit_envelope(envelope))
            .collect()
    }
}

pub(crate) fn local_model_roots() -> Vec<String> {
    if let Ok(configured) = std::env::var("JMCP_LOCAL_MODEL_ROOTS") {
        let roots = parse_model_roots(&configured);
        if !roots.is_empty() {
            return roots;
        }
    }

    let mut roots = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        push_unique(&mut roots, format!("{home}/.ollama/models"));
        push_unique(&mut roots, format!("{home}/.cache/huggingface"));
    }
    for root in ["/opt/models", "/mnt/models", "/models"] {
        push_unique(&mut roots, root.to_owned());
    }
    roots
}

fn parse_model_roots(value: &str) -> Vec<String> {
    let mut roots = Vec::new();
    for root in value.split([',', ';']) {
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            push_unique(&mut roots, trimmed.to_owned());
        }
    }
    roots
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if !values.iter().any(|existing| existing == &value) {
        values.push(value);
    }
}
