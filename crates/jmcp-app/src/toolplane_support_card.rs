use chrono::Utc;
use jmcp_domain::{
    CapabilityAuth, CapabilityCard, CapabilityExample, CapabilityTransport, EscalationRequirement,
    HealthLevel, RiskTier, SideEffectClass,
};
use serde_json::json;

pub(in crate::toolplane) fn card(
    id: &str,
    name: &str,
    owner: &str,
    provider: &str,
    description: &str,
    transport: CapabilityTransport,
    risk_tier: RiskTier,
    side_effects: SideEffectClass,
    health: HealthLevel,
) -> CapabilityCard {
    CapabilityCard {
        id: id.to_owned(),
        name: name.to_owned(),
        owner: owner.to_owned(),
        provider: provider.to_owned(),
        description: description.to_owned(),
        transport,
        risk_tier,
        schema: json!({
            "type": "object",
            "additionalProperties": true,
        }),
        cost: match risk_tier {
            RiskTier::R0 => "local read budget".to_owned(),
            RiskTier::R1 => "bounded model/read budget".to_owned(),
            RiskTier::R2 => "local scratch budget".to_owned(),
            RiskTier::R3 => "repo mutation budget after lease".to_owned(),
            RiskTier::R4 => "external durable mutation budget after approval".to_owned(),
            RiskTier::R5 => "privileged operation budget after explicit approval".to_owned(),
        },
        latency: "local-first".to_owned(),
        health,
        auth: match transport {
            CapabilityTransport::Internal | CapabilityTransport::Filesystem => CapabilityAuth::None,
            CapabilityTransport::Cli | CapabilityTransport::Pty => CapabilityAuth::LocalConfig,
            CapabilityTransport::Rest
            | CapabilityTransport::Mcp
            | CapabilityTransport::Workflow => {
                if risk_tier.requires_explicit_human_approval() {
                    CapabilityAuth::HumanApproval
                } else {
                    CapabilityAuth::LocalConfig
                }
            }
        },
        side_effects,
        escalation: EscalationRequirement::for_risk(risk_tier),
        examples: vec![CapabilityExample {
            label: "dry run".to_owned(),
            input: json!({ "dryRun": true }),
            expected_evidence: vec![format!("jmcp://capability/{id}")],
        }],
        source: "jmcp-app builtin registry".to_owned(),
        updated_at: Utc::now(),
    }
}

pub(in crate::toolplane) fn merge_capability(
    cards: &mut Vec<CapabilityCard>,
    card: CapabilityCard,
) {
    if let Some(existing) = cards.iter_mut().find(|existing| existing.id == card.id) {
        *existing = card;
    } else {
        cards.push(card);
    }
}
