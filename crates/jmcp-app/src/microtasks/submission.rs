use std::str::FromStr;

use jcp_core::{Envelope, LocalSigner, Subject};
use jmcp_domain::MicrotaskOverrides;
use serde_json::{json, Map, Value};

use crate::{AppError, AppResult};

use super::{
    catalog::{resource_intent, safety_defaults, MicrotaskDefinition, SUBMITTED_BY},
    input_selection::{microtask_concept, microtask_model_roots, microtask_repo, optional_label},
};

pub(super) fn signed_microtask_envelope(
    definition: &MicrotaskDefinition,
    overrides: MicrotaskOverrides,
    parent_action_id: Option<&str>,
    signer: &LocalSigner,
) -> AppResult<Envelope> {
    let payload = microtask_payload(definition, overrides, parent_action_id)?;
    let subject = Subject::from_str(definition.subject)?;
    Ok(signer.sign(Envelope::new(subject, definition.work_order_kind, payload)))
}

fn microtask_payload(
    definition: &MicrotaskDefinition,
    overrides: MicrotaskOverrides,
    parent_action_id: Option<&str>,
) -> AppResult<Value> {
    reject_guarded_true(overrides.live, "live")?;
    reject_guarded_true(overrides.allow_network, "allowNetwork")?;
    reject_guarded_true(overrides.allow_gpu, "allowGpu")?;
    reject_guarded_true(
        overrides.allow_external_durable_mutation,
        "allowExternalDurableMutation",
    )?;

    let max_stages = match bounded_u32(overrides.max_stages, definition.max_stages, "maxStages")? {
        Some(value) => value,
        None => definition.max_stages,
    };
    let timeout_secs = match bounded_u64(
        overrides.timeout_secs,
        definition.timeout_secs,
        "timeoutSecs",
    )? {
        Some(value) => value,
        None => definition.timeout_secs,
    };
    let repo = microtask_repo(definition, overrides.repo);
    let concept = microtask_concept(definition, overrides.concept);
    let model_roots = microtask_model_roots(definition, overrides.model_root);

    let mut inputs = Map::new();
    if let Some(repo) = &repo {
        inputs.insert("repo".to_owned(), json!(repo));
    }
    if let Some(concept) = &concept {
        inputs.insert("concept".to_owned(), json!(concept));
    }
    if !model_roots.is_empty() {
        inputs.insert("model_roots".to_owned(), json!(model_roots));
    }

    let mut payload = json!({
        "prompt": prompt_for(definition, repo.as_deref(), concept.as_deref(), &model_roots),
        "live": false,
        "evidence_oriented": true,
        "allow_network": false,
        "allow_gpu": false,
        "allow_external_durable_mutation": false,
        "max_stages": max_stages,
        "timeout_secs": timeout_secs,
        "resource_intent": resource_intent(definition),
        "inputs": inputs,
        "execution_boundary": {
            "workcell": true,
            "allowed_slices": workcell_allowed_slices(definition, repo.as_deref(), &model_roots),
            "manifest": {
                "task": definition.id,
                "resource_intent": resource_intent(definition)
            },
            "persistence": "pr_export_only",
            "direct_persistence": false,
            "pty": "disabled_by_default"
        },
        "metadata": {
            "microtask": true,
            "microtask_id": definition.id,
            "microtask_kind": definition.kind,
            "parent_action_id": parent_action_id,
            "submitted_by": SUBMITTED_BY,
            "safety": safety_defaults(definition)
        }
    });

    let run_id = match overrides.run_id {
        Some(run_id) => run_id,
        None => format!("jmcp-microtask-{}", definition.id),
    };
    payload["run_id"] = json!(run_id);
    if let Some(repo) = repo {
        payload["cwd"] = json!(repo);
    }
    if let Some(metadata) = overrides.metadata {
        payload["metadata"]["overrides"] = metadata;
    }
    Ok(payload)
}

fn workcell_allowed_slices(
    definition: &MicrotaskDefinition,
    repo: Option<&str>,
    model_roots: &[String],
) -> Vec<String> {
    let mut slices = Vec::new();
    if let Some(repo) = repo {
        slices.push(repo.to_owned());
    }
    if definition.accepts_model_root {
        slices.extend(model_roots.iter().cloned());
    }
    if slices.is_empty() {
        slices.push(definition.subject.to_owned());
    }
    slices
}

fn prompt_for(
    definition: &MicrotaskDefinition,
    repo: Option<&str>,
    concept: Option<&str>,
    model_roots: &[String],
) -> String {
    match definition.id {
        "jankurai.repo-refresh-audit" => format!(
            "Run a bounded local Jankurai proof audit for {}. Record only evidence digests.",
            optional_label(repo, ".")
        ),
        "jankurai.changed-path-audit" => format!(
            "Run a bounded local Jankurai changed-path audit for {}. Record only evidence digests.",
            optional_label(repo, ".")
        ),
        "research.concept-scan" => format!(
            "Produce an evidence-only concept scan for `{}`. Do not access the network, install tools, mutate durable state, or decide approvals.",
            optional_label(concept, "JMCP")
        ),
        "router.tool-build-probe" => format!(
            "Probe local router tool-building readiness for {}. Do not install tools, call external endpoints, or mutate durable state.",
            optional_label(repo, ".")
        ),
        "router.open-model-reasoning-survey" => format!(
            "Survey open reasoning model candidates for `{}` as bounded evidence. Do not download models or use GPU.",
            optional_label(concept, "JMCP local reasoning")
        ),
        "local-model.inventory-20b-30b" => format!(
            "Inventory local 20B-30B model readiness under [{}]. Do not load weights, use GPU, install runtimes, or call the network.",
            model_roots.join(", ")
        ),
        "local-speech.inventory-asr-tts" => {
            "Inventory local ASR and TTS readiness. Do not install models, emit audio, call the network, or mutate durable state.".to_owned()
        }
        _ => definition.summary.to_owned(),
    }
}

fn reject_guarded_true(value: Option<bool>, field: &str) -> AppResult<()> {
    if value == Some(true) {
        return Err(AppError::State(format!(
            "microtask override {field}=true requires a guarded payload policy"
        )));
    }
    Ok(())
}

fn bounded_u32(value: Option<u32>, cap: u32, field: &str) -> AppResult<Option<u32>> {
    match value {
        Some(value) if value == 0 || value > cap => Err(AppError::State(format!(
            "microtask override {field} must be between 1 and {cap}"
        ))),
        other => Ok(other),
    }
}

fn bounded_u64(value: Option<u64>, cap: u64, field: &str) -> AppResult<Option<u64>> {
    match value {
        Some(value) if value == 0 || value > cap => Err(AppError::State(format!(
            "microtask override {field} must be between 1 and {cap}"
        ))),
        other => Ok(other),
    }
}
