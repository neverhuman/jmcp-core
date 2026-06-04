use chrono::Utc;
use jmcp_domain::{
    CapabilityCard, EffectLedgerEntry, EffectStatus, SideEffectClass, ToolCallPlan, ToolCallStatus,
    ToolObservation, WorkOrder,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(crate) fn tool_invoke_effect(
    capability: &CapabilityCard,
    plan: &ToolCallPlan,
    observation: &ToolObservation,
    approval_work_order_id: Option<Uuid>,
    lease_holder: Option<&str>,
) -> Option<EffectLedgerEntry> {
    if observation.status != ToolCallStatus::Completed
        || !is_mutation_class(capability.side_effects)
    {
        return None;
    }
    let effect_kind = format!("tool.invoke.{}", side_effect_label(capability.side_effects));
    let work_order_id = approval_work_order_id.unwrap_or(plan.id);
    Some(EffectLedgerEntry {
        id: deterministic_effect_id(&[
            "tool.invoke",
            &plan.id.to_string(),
            &capability.id,
            &effect_kind,
        ]),
        work_order_id,
        lease_holder: lease_holder.unwrap_or("toolplane.broker").to_owned(),
        effect_kind,
        status: EffectStatus::Applied,
        evidence_uri: Some(format!("jmcp://tool-observations/{}", observation.id)),
        recorded_at: Utc::now(),
    })
}

pub(crate) fn bounded_zyal_policy_effect(
    work_order: &WorkOrder,
    capability_id: &str,
    policy_uri: &str,
) -> EffectLedgerEntry {
    EffectLedgerEntry {
        id: deterministic_effect_id(&[
            "zyal.policy.allow",
            &work_order.id.to_string(),
            capability_id,
            policy_uri,
        ]),
        work_order_id: work_order.id,
        lease_holder: "jmcp.full_auto".to_owned(),
        effect_kind: "zyal.policy.allow".to_owned(),
        status: EffectStatus::Applied,
        evidence_uri: Some(policy_uri.to_owned()),
        recorded_at: Utc::now(),
    }
}

fn is_mutation_class(side_effects: SideEffectClass) -> bool {
    matches!(
        side_effects,
        SideEffectClass::Scratch
            | SideEffectClass::RepoMutation
            | SideEffectClass::ExternalMutation
            | SideEffectClass::PrivilegedMutation
    )
}

fn side_effect_label(side_effects: SideEffectClass) -> &'static str {
    match side_effects {
        SideEffectClass::None => "none",
        SideEffectClass::ReadOnly => "read_only",
        SideEffectClass::Scratch => "scratch",
        SideEffectClass::RepoMutation => "repo_mutation",
        SideEffectClass::ExternalMutation => "external_mutation",
        SideEffectClass::PrivilegedMutation => "privileged_mutation",
    }
}

fn deterministic_effect_id(parts: &[&str]) -> Uuid {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_be_bytes());
        hasher.update(part.as_bytes());
    }
    let digest = hasher.finalize();
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}
