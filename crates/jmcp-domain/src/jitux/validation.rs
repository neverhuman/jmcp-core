use serde_json::Value;
use thiserror::Error;

use self::JituxValidationError::Contract;
use super::{
    action::PreparedAction,
    frame::{JituxFrame, JituxFrameBase},
    schema_validation::validate_against_embedded_schema,
    view::{DeckRankReason, PaneVm},
};

pub fn validate_jitux_frame_contract(value: &Value) -> Result<JituxFrame, JituxValidationError> {
    validate_against_embedded_schema(value).map_err(Contract)?;
    validate_required_top_level(value)?;
    let frame: JituxFrame = serde_json::from_value(value.clone())
        .map_err(|err| JituxValidationError::Contract(err.to_string()))?;
    validate_frame(&frame)?;
    Ok(frame)
}

fn validate_required_top_level(value: &Value) -> Result<(), JituxValidationError> {
    let object = value
        .as_object()
        .ok_or_else(|| Contract("JITUX frame must be a JSON object".to_owned()))?;
    for field in [
        "v",
        "type",
        "sessionId",
        "seq",
        "frameId",
        "emittedAt",
        "source",
    ] {
        if !object.contains_key(field) {
            return Err(Contract(format!(
                "JITUX frame missing required field {field}"
            )));
        }
    }
    Ok(())
}

fn validate_frame(frame: &JituxFrame) -> Result<(), JituxValidationError> {
    match frame {
        JituxFrame::DeckPatch { base, deck } => {
            validate_base(base)?;
            validate_non_empty("deck.title", &deck.title)
        }
        JituxFrame::PanePrepare { base, pane, reason } => {
            validate_base(base)?;
            validate_pane(pane)?;
            validate_non_empty("reason", reason)
        }
        JituxFrame::PaneUpsert { base, pane } | JituxFrame::CardGhost { base, pane } => {
            validate_base(base)?;
            validate_pane(pane)
        }
        JituxFrame::PaneCommit { base, pane_id } | JituxFrame::CardCommit { base, pane_id } => {
            validate_base(base)?;
            validate_non_empty("paneId", pane_id)
        }
        JituxFrame::FocusChange {
            base,
            pane_id,
            reason,
        } => {
            validate_base(base)?;
            validate_non_empty("paneId", pane_id)?;
            validate_rank_reason(reason)
        }
        JituxFrame::DeckRankChanged {
            base,
            ordered_pane_ids,
            reasons,
        } => {
            validate_base(base)?;
            for pane_id in ordered_pane_ids {
                validate_non_empty("orderedPaneIds[]", pane_id)?;
            }
            for reason in reasons {
                validate_non_empty("reasons[].paneId", &reason.pane_id)?;
                validate_rank_reason(&reason.reason)?;
            }
            Ok(())
        }
        JituxFrame::CardHydrated {
            base,
            pane_id,
            prepared_tabs: _,
        } => {
            validate_base(base)?;
            validate_non_empty("paneId", pane_id)
        }
        JituxFrame::EvidenceAttach {
            base,
            pane_id,
            evidence,
            freshness_ms: _,
            confidence,
        } => {
            validate_base(base)?;
            validate_non_empty("paneId", pane_id)?;
            if let Some(confidence) = confidence {
                validate_probability("confidence", *confidence)?;
            }
            for item in evidence {
                validate_non_empty("evidence[].id", &item.id)?;
                validate_non_empty("evidence[].label", &item.label)?;
                validate_non_empty("evidence[].uri", &item.uri)?;
            }
            Ok(())
        }
        JituxFrame::ActionReady {
            base,
            pane_id,
            action,
        } => {
            validate_base(base)?;
            validate_non_empty("paneId", pane_id)?;
            validate_action(action)
        }
        JituxFrame::SessionDone { base, summary } => {
            validate_base(base)?;
            validate_non_empty("summary", summary)
        }
        JituxFrame::SessionError { base, error } => {
            validate_base(base)?;
            validate_non_empty("error.code", &error.code)?;
            validate_non_empty("error.message", &error.message)?;
            if let Some(pane_id) = &error.pane_id {
                validate_non_empty("error.paneId", pane_id)?;
            }
            Ok(())
        }
    }
}

fn validate_base(base: &JituxFrameBase) -> Result<(), JituxValidationError> {
    if base.v != 1 {
        return Err(Contract(format!(
            "JITUX frame version must be 1, got {}",
            base.v
        )));
    }
    validate_non_empty("sessionId", &base.session_id)?;
    validate_non_empty("frameId", &base.frame_id)
}

fn validate_pane(pane: &PaneVm) -> Result<(), JituxValidationError> {
    validate_non_empty("pane.id", &pane.id)?;
    validate_non_empty("pane.title", &pane.title)?;
    validate_finite("pane.rank", pane.rank)?;
    validate_probability("pane.confidence", pane.confidence)?;
    for counter in &pane.preview.counters {
        validate_non_empty("pane.preview.counters[].label", &counter.label)?;
    }
    Ok(())
}

fn validate_rank_reason(reason: &DeckRankReason) -> Result<(), JituxValidationError> {
    validate_finite("reason.score", reason.score)?;
    validate_finite("reason.factors.risk", reason.factors.risk)?;
    validate_finite("reason.factors.blockedness", reason.factors.blockedness)?;
    validate_finite(
        "reason.factors.approvalExpiryPressure",
        reason.factors.approval_expiry_pressure,
    )?;
    validate_finite(
        "reason.factors.leasePressure",
        reason.factors.lease_pressure,
    )?;
    validate_finite(
        "reason.factors.adapterDegradedWeight",
        reason.factors.adapter_degraded_weight,
    )?;
    validate_finite(
        "reason.factors.evidenceGapWeight",
        reason.factors.evidence_gap_weight,
    )?;
    validate_finite(
        "reason.factors.userQueryRelevance",
        reason.factors.user_query_relevance,
    )?;
    validate_finite("reason.factors.freshness", reason.factors.freshness)?;
    validate_finite(
        "reason.factors.downstreamBlastRadius",
        reason.factors.downstream_blast_radius,
    )?;
    validate_non_empty("reason.explanation", &reason.explanation)
}

fn validate_action(action: &PreparedAction) -> Result<(), JituxValidationError> {
    validate_non_empty("action.id", &action.id)?;
    validate_non_empty("action.label", &action.label)?;
    validate_non_empty("action.command", &action.command)?;
    validate_non_empty("action.reason", &action.reason)?;
    action.validate_no_secret_material()
}

fn validate_non_empty(field: &str, value: &str) -> Result<(), JituxValidationError> {
    if value.trim().is_empty() {
        return Err(Contract(format!("{field} must not be empty")));
    }
    Ok(())
}

fn validate_probability(field: &str, value: f32) -> Result<(), JituxValidationError> {
    validate_finite(field, value)?;
    if !(0.0..=1.0).contains(&value) {
        return Err(Contract(format!("{field} must be between 0 and 1")));
    }
    Ok(())
}

fn validate_finite(field: &str, value: f32) -> Result<(), JituxValidationError> {
    if !value.is_finite() {
        return Err(Contract(format!("{field} must be finite")));
    }
    Ok(())
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum JituxValidationError {
    #[error("JITUX contract violation: {0}")]
    Contract(String),
    #[error("JITUX prepared action contains obvious secret material")]
    SecretMaterial,
}
