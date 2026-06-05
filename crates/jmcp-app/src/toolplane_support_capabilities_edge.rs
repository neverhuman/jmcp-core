use jmcp_domain::{CapabilityCard, CapabilityTransport, HealthLevel, RiskTier, SideEffectClass};

use super::card::card;

pub(super) fn cards(jailgun: HealthLevel, veox: HealthLevel) -> Vec<CapabilityCard> {
    vec![
        card(
            "jailgun.run",
            "Jailgun Bounded Run",
            "jailgun",
            "jailgun",
            "Submit bounded Jailgun agent runs through JMCP leases and approval policy.",
            CapabilityTransport::Rest,
            RiskTier::R4,
            SideEffectClass::ExternalMutation,
            jailgun,
        ),
        card(
            "veox.submit",
            "VEOX Submit",
            "veox",
            "veox",
            "Submit encrypted warp processing work after explicit approval.",
            CapabilityTransport::Workflow,
            RiskTier::R4,
            SideEffectClass::ExternalMutation,
            veox,
        ),
        card(
            "veox.status",
            "VEOX Status",
            "veox",
            "veox",
            "Read VEOX split-repo and warp processing status.",
            CapabilityTransport::Filesystem,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            veox,
        ),
        card(
            "veox.results",
            "VEOX Results",
            "veox",
            "veox",
            "Read bounded VEOX proof/result artifacts for import review.",
            CapabilityTransport::Filesystem,
            RiskTier::R0,
            SideEffectClass::ReadOnly,
            veox,
        ),
        card(
            "veox.import",
            "VEOX Import",
            "veox",
            "veox",
            "Import selected VEOX results through JMCP approval and audit.",
            CapabilityTransport::Workflow,
            RiskTier::R4,
            SideEffectClass::RepoMutation,
            veox,
        ),
        card(
            "veox.publication-plan",
            "VEOX Publication Plan",
            "veox",
            "zyal",
            "Turn VEOX results into a ZYAL-backed publication plan without publishing.",
            CapabilityTransport::Workflow,
            RiskTier::R2,
            SideEffectClass::Scratch,
            veox,
        ),
    ]
}
