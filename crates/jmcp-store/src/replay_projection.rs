use crate::projection::{ReplayProjection, ToolplaneProjectionRecord};
use crate::{SqliteStore, StoreResult};
use jmcp_domain::{
    AdapterHealth, Approval, ApprovalChallenge, AttentionPacket, DatasetManifest,
    EffectLedgerEntry, EvaluationRun, Evidence, FineTuneCandidate, IncidentRecord, InventoryCard,
    JailgunRegistration, Lease, MemoryRecord, ModelAdapterVersion, PromotionDecision,
    VoiceLexiconEntry, VoiceSession, VoiceTurnRecord, WorkOrder,
};
use serde_json::Value;
use uuid::Uuid;

impl SqliteStore {
    pub(crate) fn replay_projection(&self) -> StoreResult<ReplayProjection> {
        let mut stmt = self.conn.prepare(
            "select id, aggregate_id, event_type, data, created_at from events order by id asc",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;

        let mut projection = ReplayProjection::default();
        for row in rows {
            let (event_id, aggregate_id, event_type, data, event_created_at) = row?;
            let aggregate_id = Uuid::parse_str(&aggregate_id)?;
            apply_event(
                &mut projection,
                event_id,
                aggregate_id,
                &event_type,
                &data,
                &event_created_at,
            )?;
        }
        Ok(projection)
    }
}

fn apply_event(
    projection: &mut ReplayProjection,
    event_id: i64,
    aggregate_id: Uuid,
    event_type: &str,
    data: &str,
    event_created_at: &str,
) -> StoreResult<()> {
    match event_type {
        event if is_work_order_snapshot_event(event) => {
            let work_order: WorkOrder = serde_json::from_str(data)?;
            projection.work_orders.insert(work_order.id, work_order);
        }
        "lease.granted" => projection.leases.push(serde_json::from_str::<Lease>(data)?),
        "approval.recorded" => projection
            .approvals
            .push(serde_json::from_str::<Approval>(data)?),
        "approval.challenge.recorded" => projection
            .approval_challenges
            .push(serde_json::from_str::<ApprovalChallenge>(data)?),
        "evidence.recorded" => {
            let evidence: Evidence = serde_json::from_str(data)?;
            attach_work_order_evidence(projection, aggregate_id, &evidence);
            projection
                .evidence
                .push((work_order_id(aggregate_id), evidence));
        }
        "adapter.health.reported" => projection
            .adapter_health
            .push(serde_json::from_str::<AdapterHealth>(data)?),
        "effect.recorded" => projection
            .effects
            .push(serde_json::from_str::<EffectLedgerEntry>(data)?),
        "voice.session.recorded" => projection
            .voice_sessions
            .push(serde_json::from_str::<VoiceSession>(data)?),
        "attention.packet.recorded" => projection
            .attention_packets
            .push(serde_json::from_str::<AttentionPacket>(data)?),
        "memory.recorded" => projection
            .memory_records
            .push(serde_json::from_str::<MemoryRecord>(data)?),
        "inventory.card.recorded" => projection
            .inventory_cards
            .push(serde_json::from_str::<InventoryCard>(data)?),
        "promotion.decision.recorded" => projection
            .promotion_decisions
            .push(serde_json::from_str::<PromotionDecision>(data)?),
        "incident.recorded" => projection
            .incident_records
            .push(serde_json::from_str::<IncidentRecord>(data)?),
        "jailgun.registration.recorded" => projection
            .jailgun_registrations
            .push(serde_json::from_str::<JailgunRegistration>(data)?),
        "voice.turn.recorded" => projection
            .voice_turn_records
            .push(serde_json::from_str::<VoiceTurnRecord>(data)?),
        "voice.lexicon.recorded" => projection
            .voice_lexicon_entries
            .push(serde_json::from_str::<VoiceLexiconEntry>(data)?),
        "finetune.candidate.recorded" => projection
            .fine_tune_candidates
            .push(serde_json::from_str::<FineTuneCandidate>(data)?),
        "finetune.dataset.recorded" => projection
            .dataset_manifests
            .push(serde_json::from_str::<DatasetManifest>(data)?),
        "finetune.evaluation.recorded" => projection
            .evaluation_runs
            .push(serde_json::from_str::<EvaluationRun>(data)?),
        "finetune.model_adapter.recorded" => projection
            .model_adapter_versions
            .push(serde_json::from_str::<ModelAdapterVersion>(data)?),
        event_type => apply_toolplane_event(
            projection,
            aggregate_id,
            event_id,
            event_type,
            data,
            event_created_at,
        )?,
    }
    Ok(())
}

fn attach_work_order_evidence(
    projection: &mut ReplayProjection,
    aggregate_id: Uuid,
    evidence: &Evidence,
) {
    if let Some(work_order) = projection.work_orders.get_mut(&aggregate_id) {
        if !work_order
            .evidence
            .iter()
            .any(|item| item.uri == evidence.uri)
        {
            work_order.evidence.push(evidence.clone());
        }
    }
}

fn work_order_id(aggregate_id: Uuid) -> Option<Uuid> {
    if aggregate_id == Uuid::nil() {
        None
    } else {
        Some(aggregate_id)
    }
}

fn apply_toolplane_event(
    projection: &mut ReplayProjection,
    aggregate_id: Uuid,
    event_id: i64,
    event_type: &str,
    data: &str,
    event_created_at: &str,
) -> StoreResult<()> {
    let Some(kind) = toolplane_kind(event_type) else {
        return Ok(());
    };
    let data: Value = serde_json::from_str(data)?;
    projection
        .toolplane_records
        .push(ToolplaneProjectionRecord {
            id: toolplane_record_id(&data, aggregate_id, event_id),
            kind: kind.to_owned(),
            updated_at: toolplane_updated_at(&data).unwrap_or_else(|| event_created_at.to_owned()),
            data,
        });
    Ok(())
}

fn is_work_order_snapshot_event(event_type: &str) -> bool {
    event_type.starts_with("work_order.")
        || matches!(
            event_type,
            "microtask.leased" | "microtask.completed" | "microtask.failed"
        )
}

fn toolplane_kind(event_type: &str) -> Option<&'static str> {
    match event_type {
        "capability.card.recorded" => Some("capability_card"),
        "tool.call.planned" => Some("tool_call_plan"),
        "tool.observation.recorded" => Some("tool_observation"),
        "plan.dag.recorded" => Some("plan_dag"),
        "ask.response.recorded" => Some("ask_response"),
        "escalation.packet.recorded" => Some("escalation_packet"),
        "memory.proposal.recorded" => Some("memory_proposal"),
        "memory.quarantine.recorded" => Some("memory_quarantine"),
        "memory.context_pack.recorded" => Some("memory_context_pack"),
        "memory.maintenance.recorded" => Some("memory_maintenance_report"),
        "process.observation.recorded" => Some("process_observation"),
        "agent.session.recorded" => Some("agent_session"),
        "agent.session.frame.recorded" => Some("agent_session_frame"),
        _ => None,
    }
}

fn toolplane_record_id(data: &Value, aggregate_id: Uuid, event_id: i64) -> String {
    match data.get("id").and_then(Value::as_str) {
        Some(id) => id.to_owned(),
        None if aggregate_id != Uuid::nil() => aggregate_id.to_string(),
        None => format!("event:{event_id}"),
    }
}

fn toolplane_updated_at(data: &Value) -> Option<String> {
    for key in [
        "updatedAt",
        "observedAt",
        "createdAt",
        "startedAt",
        "updated_at",
        "observed_at",
        "created_at",
        "started_at",
    ] {
        if let Some(value) = data.get(key).and_then(Value::as_str) {
            return Some(value.to_owned());
        }
    }
    None
}
