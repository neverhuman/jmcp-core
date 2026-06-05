use jmcp_domain::{CapabilityCard, CapabilityTransport, HealthLevel, RiskTier, SideEffectClass};

use super::card::card;

pub(super) fn cards(health: HealthLevel) -> Vec<CapabilityCard> {
    vec![
        card(
            "jankurai.proof.audit",
            "Jankurai Proof Audit",
            "jankurai",
            "jankurai",
            "Run or inspect local standards, proof, drift, risk, and repair-plan evidence.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            health,
        ),
        card(
            "jankurai.risk.repair-plan",
            "Jankurai Risk Repair Plan",
            "jankurai",
            "jankurai",
            "Produce standards-backed risk and repair-plan observations.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            health,
        ),
        card(
            "jankurai.rules.list",
            "Jankurai Rules",
            "jankurai",
            "jankurai",
            "Inspect local Jankurai rules and standards entrypoints.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            health,
        ),
        card(
            "jankurai.lane.list",
            "Jankurai Proof Lanes",
            "jankurai",
            "jankurai",
            "Inspect Jankurai proof lane and route metadata.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            health,
        ),
        card(
            "jankurai.security.audit",
            "Jankurai Security Audit",
            "jankurai",
            "jankurai",
            "Route security and approval-gate questions to Jankurai-backed evidence.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            health,
        ),
        card(
            "jankurai.coverage.audit",
            "Jankurai Coverage Audit",
            "jankurai",
            "jankurai",
            "Route coverage and proof-source questions to Jankurai coverage evidence.",
            CapabilityTransport::Cli,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            health,
        ),
    ]
}
