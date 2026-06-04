use std::str::FromStr;

use jcp_core::{Envelope, LocalSigner, Subject};
use jmcp_domain::{
    AutonomousActionCard, AutonomousActionMode, AutonomousActionOverrides, AutonomousActionSubject,
    AutonomousWorkOrderKind, CapabilityCard, ToolCallRequest, ToolObservation, WorkOrder,
};
use serde_json::{json, Value};

use crate::zyal_manifests::{load_zyal_catalog, ZyalManifest};
use crate::{AppError, AppResult, AppState};

const SUBMITTED_BY: &str = "jmcp.full_auto";
const ZYAL_RUN_KIND: &str = "zyal.run";

impl AppState {
    pub fn list_autonomous_actions(&self) -> AppResult<Vec<AutonomousActionCard>> {
        load_zyal_catalog()
            .manifests
            .iter()
            .map(action_card)
            .collect()
    }

    pub fn submit_autonomous_action(
        &self,
        id: &str,
        overrides: AutonomousActionOverrides,
    ) -> AppResult<WorkOrder> {
        let action = action_by_id(id)?;
        let payload = action_payload(&action, overrides)?;
        let subject = Subject::from_str(&action.subject())?;
        let signer = LocalSigner::load_or_create_default()?;
        let envelope = signer.sign(Envelope::new(subject, ZYAL_RUN_KIND, payload));
        self.submit_envelope(envelope)
    }

    pub fn list_zyal_manifests(&self) -> AppResult<Value> {
        Ok(load_zyal_catalog().to_value())
    }

    pub fn get_zyal_manifest(&self, id: &str) -> AppResult<Value> {
        Ok(action_by_id(id)?.to_value())
    }

    pub fn plan_zyal_manifest(
        &self,
        id: &str,
        overrides: AutonomousActionOverrides,
    ) -> AppResult<ToolObservation> {
        let action = action_by_id(id)?;
        let payload = action_payload(&action, overrides)?;
        self.dry_run_tool(
            ZYAL_RUN_KIND,
            ToolCallRequest {
                input: payload,
                reason: Some(format!("plan ZYAL manifest {}", action.id)),
                lease_holder: None,
                idempotency_key: Some(format!("zyal-manifest-plan-{}", action.id)),
                approval_work_order_id: None,
            },
        )
    }

    pub fn run_zyal_manifest(
        &self,
        id: &str,
        overrides: AutonomousActionOverrides,
    ) -> AppResult<WorkOrder> {
        self.submit_autonomous_action(id, overrides)
    }

    pub(crate) fn zyal_manifest_capabilities(&self) -> AppResult<Vec<CapabilityCard>> {
        Ok(load_zyal_catalog()
            .manifests
            .iter()
            .map(ZyalManifest::capability_card)
            .collect())
    }
}

pub(crate) fn validate_autonomous_action_id(id: &str) -> AppResult<()> {
    action_by_id(id).map(|_| ())
}

fn action_by_id(id: &str) -> AppResult<ZyalManifest> {
    load_zyal_catalog()
        .manifests
        .into_iter()
        .find(|action| action.id == id)
        .ok_or_else(|| AppError::State(format!("unknown autonomous action: {id}")))
}

fn action_card(action: &ZyalManifest) -> AppResult<AutonomousActionCard> {
    Ok(AutonomousActionCard {
        id: action.id.clone(),
        title: action.metadata.name.clone(),
        summary: action.summary.clone(),
        mode: AutonomousActionMode::FullAuto,
        subject: AutonomousActionSubject(action.subject()),
        work_order_kind: AutonomousWorkOrderKind(ZYAL_RUN_KIND.to_owned()),
        manifest: action.metadata.clone(),
        safety: action.safety.clone(),
    })
}

fn action_payload(action: &ZyalManifest, overrides: AutonomousActionOverrides) -> AppResult<Value> {
    if overrides.live == Some(true) {
        return Err(AppError::State(
            "autonomous action live=true override requires an approval policy".to_owned(),
        ));
    }

    let max_stages = bounded_u32(overrides.max_stages, action.safety.max_stages, "maxStages")?
        .unwrap_or(action.safety.max_stages);
    let time_budget_hours = bounded_f64(
        overrides.time_budget_hours,
        action.safety.time_budget_hours,
        "timeBudgetHours",
    )?
    .unwrap_or(action.safety.time_budget_hours);
    let per_phase_timeout_secs = bounded_u64(
        overrides.per_phase_timeout_secs,
        action.safety.per_phase_timeout_secs,
        "perPhaseTimeoutSecs",
    )?
    .unwrap_or(action.safety.per_phase_timeout_secs);
    let poll_timeout_secs = bounded_u64(
        overrides.poll_timeout_secs,
        action.safety.poll_timeout_secs,
        "pollTimeoutSecs",
    )?
    .unwrap_or(action.safety.poll_timeout_secs);

    let mut payload = json!({
        "manifest": &action.manifest,
        "run_id": overrides.run_id.unwrap_or_else(|| format!("jmcp-full-auto-{}", action.id)),
        "live": false,
        "max_stages": max_stages,
        "time_budget_hours": time_budget_hours,
        "per_phase_timeout_secs": per_phase_timeout_secs,
        "poll_timeout_secs": poll_timeout_secs,
        "execution_boundary": {
            "workcell": true,
            "allowed_slices": [
                &action.path
            ],
            "manifest": {
                "id": &action.id,
                "path": &action.path,
                "sha256": &action.metadata.sha256
            },
            "persistence": "pr_export_only",
            "direct_persistence": false,
            "pty": "pty_disabled"
        },
        "metadata": {
            "submitted_by": SUBMITTED_BY,
            "autonomous_action_id": &action.id,
            "manifest_path": &action.path,
            "mode": "evidence_oriented"
        }
    });

    if let Some(db) = overrides.db {
        payload["db"] = json!(db);
    }
    if let Some(metadata) = overrides.metadata {
        payload["metadata"]["overrides"] = metadata;
    }
    Ok(payload)
}

fn bounded_u32(value: Option<u32>, cap: u32, field: &str) -> AppResult<Option<u32>> {
    match value {
        Some(value) if value == 0 || value > cap => Err(AppError::State(format!(
            "autonomous action override {field} must be between 1 and {cap}"
        ))),
        other => Ok(other),
    }
}

fn bounded_u64(value: Option<u64>, cap: u64, field: &str) -> AppResult<Option<u64>> {
    match value {
        Some(value) if value == 0 || value > cap => Err(AppError::State(format!(
            "autonomous action override {field} must be between 1 and {cap}"
        ))),
        other => Ok(other),
    }
}

fn bounded_f64(value: Option<f64>, cap: f64, field: &str) -> AppResult<Option<f64>> {
    match value {
        Some(value) if !value.is_finite() || value <= 0.0 || value > cap => {
            Err(AppError::State(format!(
                "autonomous action override {field} must be greater than 0 and no more than {cap}"
            )))
        }
        other => Ok(other),
    }
}
