//! System-context capsule assembly for the voice-brain.
//!
//! Each turn is reasoned with a system capsule built from three parts: a live
//! **toolset-awareness** list (every capability + risk tier + health, so the
//! brain knows what it can ask JMCP to run), a fixed **glossary** of our special
//! names (so it reasons accurately about the system), and an optional low-weight
//! **persona** capsule (tone only, never task instructions, and only when
//! human-promoted). All functions here are pure so the capsule is testable
//! without a live catalog.

use jmcp_domain::{CapabilityCard, HealthLevel, PersonaCapsule, PersonaPromotionState, RiskTier};

/// How many capabilities to enumerate before summarizing the remainder, to keep
/// the capsule token-bounded.
const MAX_LISTED_CAPABILITIES: usize = 60;
/// Persona text is only injected at or below this weight ceiling, so tone can
/// shift without the capsule overpowering correctness.
const PERSONA_WEIGHT_CEILING: f32 = 0.35;

/// The special-name glossary so the reasoner is accurate about our system.
pub(crate) fn glossary_capsule() -> &'static str {
    "Glossary of system names:\n\
     - jmcp: this control plane; owns policy, escalation, audit, and the gated tool broker.\n\
     - jeryu: the code-graph and local forge backend (symbol/callgraph/ownership queries).\n\
     - jankurai: the governance standard and audit ratchet (rules, owners, release readiness).\n\
     - jekko: the cognition engine that reasons and runs worker jobs.\n\
     - zyal: advanced memory and multi-stage superworkflow runtime driven through jekko.\n\
     - jnoccio: the router that auto-selects model, provider, and key for completions.\n\
     - jailgun: the external-submission ingest surface.\n\
     - veox: the artifact store."
}

/// Render the toolset-awareness section from the live capability catalog.
pub(crate) fn toolset_capsule(cards: &[CapabilityCard]) -> String {
    let mut sorted: Vec<&CapabilityCard> = cards.iter().collect();
    sorted.sort_by(|a, b| a.risk_tier.cmp(&b.risk_tier).then(a.id.cmp(&b.id)));

    let mut out = String::from("Available tools (id [risk, health]: purpose):\n");
    for card in sorted.iter().take(MAX_LISTED_CAPABILITIES) {
        out.push_str(&format!(
            "- {} [{}, {}]: {}\n",
            card.id,
            risk_label(card.risk_tier),
            health_label(card.health),
            truncate(&card.description, 80),
        ));
    }
    if sorted.len() > MAX_LISTED_CAPABILITIES {
        out.push_str(&format!(
            "(+{} more capabilities available on request)\n",
            sorted.len() - MAX_LISTED_CAPABILITIES
        ));
    }
    out.push_str(
        "Request a tool only via its exact id; JMCP routes every call through its risk policy \
         (R0-R1 run directly, R2+ require lease/approval), so higher-risk tools may be gated.",
    );
    out
}

/// Build the full system capsule: role + toolset + glossary + persona.
pub(crate) fn build_system_capsule(
    cards: &[CapabilityCard],
    persona: Option<&PersonaCapsule>,
) -> String {
    let mut capsule = String::from(
        "You are the JMCP voice assistant. Answer accurately and concisely, and use the live \
         tools below when you need real data. Never invent tool results.\n\n",
    );
    capsule.push_str(&toolset_capsule(cards));
    capsule.push_str("\n\n");
    capsule.push_str(glossary_capsule());
    if let Some(persona) = persona {
        if let Some(note) = persona_note(persona) {
            capsule.push_str("\n\n");
            capsule.push_str(&note);
        }
    }
    capsule
}

/// Render the persona note only when the capsule is promoted and low-weight.
///
/// Returns `None` for proposed/retired capsules or weights above the ceiling, so
/// only human-reviewed, low-weight personas ever reach the reasoner — and they
/// guide tone, explicitly subordinate to correctness.
fn persona_note(persona: &PersonaCapsule) -> Option<String> {
    if persona.promotion_state != PersonaPromotionState::Promoted {
        return None;
    }
    if persona.weight > PERSONA_WEIGHT_CEILING || persona.text.trim().is_empty() {
        return None;
    }
    Some(format!(
        "Persona (low weight {:.2} — influences tone only, never overrides correctness or \
         tool choice): {}",
        persona.weight,
        persona.text.trim()
    ))
}

fn risk_label(tier: RiskTier) -> &'static str {
    match tier {
        RiskTier::R0 => "R0",
        RiskTier::R1 => "R1",
        RiskTier::R2 => "R2",
        RiskTier::R3 => "R3",
        RiskTier::R4 => "R4",
        RiskTier::R5 => "R5",
    }
}

fn health_label(health: HealthLevel) -> &'static str {
    match health {
        HealthLevel::Nominal => "nominal",
        HealthLevel::Watch => "watch",
        HealthLevel::Degraded => "degraded",
        HealthLevel::Blocked => "blocked",
    }
}

fn truncate(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use jmcp_domain::{
        CapabilityAuth, CapabilityTransport, EscalationRequirement, SideEffectClass,
    };
    use uuid::Uuid;

    fn card(id: &str, risk: RiskTier) -> CapabilityCard {
        CapabilityCard {
            id: id.to_owned(),
            name: id.to_owned(),
            owner: "jmcp".to_owned(),
            provider: "jmcp".to_owned(),
            description: "does a thing".to_owned(),
            transport: CapabilityTransport::Internal,
            risk_tier: risk,
            schema: serde_json::json!({}),
            cost: "low".to_owned(),
            latency: "fast".to_owned(),
            health: HealthLevel::Nominal,
            auth: CapabilityAuth::None,
            side_effects: SideEffectClass::ReadOnly,
            escalation: EscalationRequirement::for_risk(risk),
            examples: Vec::new(),
            source: "test".to_owned(),
            updated_at: Utc::now(),
        }
    }

    fn persona(state: PersonaPromotionState, weight: f32) -> PersonaCapsule {
        PersonaCapsule {
            id: Uuid::nil(),
            text: "be brief and code-first".to_owned(),
            weight,
            promotion_state: state,
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn system_capsule_lists_tools_and_glossary() {
        let cards = vec![
            card("veox.status", RiskTier::R0),
            card("zyal.run", RiskTier::R4),
        ];
        let capsule = build_system_capsule(&cards, None);
        assert!(capsule.contains("veox.status [R0, nominal]"));
        assert!(capsule.contains("zyal.run [R4, nominal]"));
        assert!(capsule.contains("jankurai: the governance"));
    }

    #[test]
    fn only_promoted_low_weight_persona_is_injected() {
        let cards = vec![card("veox.status", RiskTier::R0)];
        // Promoted + low weight -> injected.
        let injected =
            build_system_capsule(&cards, Some(&persona(PersonaPromotionState::Promoted, 0.2)));
        assert!(injected.contains("be brief and code-first"));
        // Proposed -> never injected.
        let proposed =
            build_system_capsule(&cards, Some(&persona(PersonaPromotionState::Proposed, 0.2)));
        assert!(!proposed.contains("be brief and code-first"));
        // Promoted but over the weight ceiling -> not injected.
        let heavy =
            build_system_capsule(&cards, Some(&persona(PersonaPromotionState::Promoted, 0.9)));
        assert!(!heavy.contains("be brief and code-first"));
    }

    #[test]
    fn capsule_is_bounded_when_catalog_is_large() {
        let cards: Vec<CapabilityCard> = (0..(MAX_LISTED_CAPABILITIES + 5))
            .map(|i| card(&format!("cap.{i:03}"), RiskTier::R0))
            .collect();
        let capsule = build_system_capsule(&cards, None);
        assert!(capsule.contains("more capabilities available on request"));
    }
}
