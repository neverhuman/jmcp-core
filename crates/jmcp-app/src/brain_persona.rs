//! Persona-capsule lifecycle for the voice-brain (capture → gated promotion).
//!
//! A persona is emergent and tone-only. New capsules are captured as
//! [`PersonaPromotionState::Proposed`] and never influence the brain. Promotion
//! is escalation-gated: [`AppState::promote_persona`] records an R3
//! [`EscalationPacket`] for human review alongside the state change, so a tone
//! shift always leaves an auditable approval trail before it can reach a turn.

use chrono::Utc;
use jmcp_domain::{EscalationPacket, Evidence, PersonaCapsule, PersonaPromotionState, RiskTier};
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};

/// Persona injection weights are clamped into this range; the capsule builder
/// additionally refuses to inject anything above its own low ceiling.
const MAX_PERSONA_WEIGHT: f32 = 1.0;

impl AppState {
    /// List every persona capsule (proposed, promoted, or retired).
    pub fn list_personas(&self) -> AppResult<Vec<PersonaCapsule>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_persona_capsules()?)
    }

    /// Capture a new persona capsule as proposed; it does not influence tone
    /// until it is promoted through the gated path.
    pub fn propose_persona(&self, text: String, weight: f32) -> AppResult<PersonaCapsule> {
        let capsule = PersonaCapsule {
            id: Uuid::new_v4(),
            text,
            weight: weight.clamp(0.0, MAX_PERSONA_WEIGHT),
            promotion_state: PersonaPromotionState::Proposed,
            updated_at: Utc::now(),
        };
        self.store
            .lock()
            .expect("store lock")
            .record_persona_capsule(&capsule)?;
        Ok(capsule)
    }

    /// Promote a persona capsule, recording an R3 escalation for human review.
    ///
    /// The capsule becomes eligible for low-weight injection and the escalation
    /// packet preserves the who/what/why of the tone change in the effect ledger.
    pub fn promote_persona(&self, id: Uuid) -> AppResult<PersonaCapsule> {
        let store = self.store.lock().expect("store lock");
        let mut capsule = store
            .get_persona_capsule(id)?
            .ok_or_else(|| AppError::State(format!("persona capsule not found: {id}")))?;
        capsule.promotion_state = PersonaPromotionState::Promoted;
        capsule.updated_at = Utc::now();
        store.record_persona_capsule(&capsule)?;
        store.record_escalation_packet(&promotion_escalation(&capsule))?;
        Ok(capsule)
    }
}

fn promotion_escalation(capsule: &PersonaCapsule) -> EscalationPacket {
    let now = Utc::now();
    EscalationPacket {
        id: Uuid::new_v4(),
        title: "Voice-brain persona promotion".to_owned(),
        reason: format!(
            "persona {} promoted at weight {:.2}; tone-only guidance now eligible for low-weight injection",
            capsule.id, capsule.weight
        ),
        risk_tier: RiskTier::R3,
        requested_approval: true,
        rollback_plan: Some(
            "Retire the persona capsule to remove it from the turn system context.".to_owned(),
        ),
        evidence: vec![Evidence {
            kind: "persona.capsule".to_owned(),
            uri: format!("jmcp://voice-brain/persona/{}", capsule.id),
            captured_at: now,
        }],
        created_at: now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmcp_store::SqliteStore;

    fn state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[test]
    fn proposed_persona_is_not_active_until_promoted() {
        let app = state();
        let capsule = app
            .propose_persona("be brief and code-first".to_owned(), 0.2)
            .unwrap();
        assert_eq!(capsule.promotion_state, PersonaPromotionState::Proposed);
        assert!(app.active_persona().unwrap().is_none());

        let promoted = app.promote_persona(capsule.id).unwrap();
        assert_eq!(promoted.promotion_state, PersonaPromotionState::Promoted);
        assert_eq!(app.active_persona().unwrap().unwrap().id, capsule.id);
    }

    #[test]
    fn promotion_records_one_escalation_for_review() {
        let app = state();
        let capsule = app
            .propose_persona("warm and concise".to_owned(), 0.25)
            .unwrap();
        app.promote_persona(capsule.id).unwrap();
        let ledger = app.tool_calls().unwrap();
        let escalations = ledger["escalations"].as_array().unwrap();
        assert_eq!(escalations.len(), 1);
        assert_eq!(escalations[0]["riskTier"], "r3");
    }

    #[test]
    fn promote_unknown_persona_errors() {
        let app = state();
        assert!(app.promote_persona(Uuid::new_v4()).is_err());
    }
}
