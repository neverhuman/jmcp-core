use chrono::Utc;
use jmcp_domain::{CapabilityCard, EscalationPacket, Evidence, RiskTier};
use serde_json::{json, Value};
use uuid::Uuid;

pub(in crate::toolplane) fn dry_run_output(capability: &CapabilityCard) -> Value {
    json!({
        "accepted": true,
        "dryRun": true,
        "capabilityId": capability.id,
        "riskTier": capability.risk_tier,
        "leaseRequired": capability.escalation.lease_required,
        "approvalRequired": capability.escalation.approval_required,
        "explicitHumanApproval": capability.escalation.explicit_human_approval,
        "sideEffects": capability.side_effects,
    })
}

pub(in crate::toolplane) fn escalation_for(
    risk_tier: RiskTier,
    title: &str,
    reason: String,
) -> EscalationPacket {
    EscalationPacket {
        id: Uuid::new_v4(),
        title: title.to_owned(),
        reason,
        risk_tier,
        requested_approval: risk_tier.requires_approval_gate() || risk_tier.requires_lease(),
        rollback_plan: if risk_tier >= RiskTier::R4 {
            Some(
                "Do not run the external mutation; keep the request as an audit-only packet."
                    .to_owned(),
            )
        } else {
            None
        },
        evidence: vec![evidence("policy.gate", "jmcp://policy/escalation-model")],
        created_at: Utc::now(),
    }
}

pub(in crate::toolplane) fn evidence(kind: &str, uri: &str) -> Evidence {
    Evidence {
        kind: kind.to_owned(),
        uri: uri.to_owned(),
        captured_at: Utc::now(),
    }
}
