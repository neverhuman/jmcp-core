use crate::StoreResult;
use chrono::Utc;
use jmcp_domain::{
    AdapterHealth, Approval, ApprovalChallenge, AttentionPacket, DatasetManifest,
    EffectLedgerEntry, EvaluationRun, Evidence, FineTuneCandidate, IncidentRecord, InventoryCard,
    JailgunRegistration, Lease, MemoryRecord, ModelAdapterVersion, PromotionDecision,
    VoiceLexiconEntry, VoiceSession, VoiceTurnRecord, WorkOrder,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Default)]
pub(crate) struct ReplayProjection {
    pub(crate) work_orders: HashMap<Uuid, WorkOrder>,
    pub(crate) leases: Vec<Lease>,
    pub(crate) approvals: Vec<Approval>,
    pub(crate) approval_challenges: Vec<ApprovalChallenge>,
    pub(crate) evidence: Vec<(Option<Uuid>, Evidence)>,
    pub(crate) adapter_health: Vec<AdapterHealth>,
    pub(crate) effects: Vec<EffectLedgerEntry>,
    pub(crate) voice_sessions: Vec<VoiceSession>,
    pub(crate) attention_packets: Vec<AttentionPacket>,
    pub(crate) memory_records: Vec<MemoryRecord>,
    pub(crate) inventory_cards: Vec<InventoryCard>,
    pub(crate) promotion_decisions: Vec<PromotionDecision>,
    pub(crate) incident_records: Vec<IncidentRecord>,
    pub(crate) jailgun_registrations: Vec<JailgunRegistration>,
    pub(crate) voice_turn_records: Vec<VoiceTurnRecord>,
    pub(crate) voice_lexicon_entries: Vec<VoiceLexiconEntry>,
    pub(crate) fine_tune_candidates: Vec<FineTuneCandidate>,
    pub(crate) dataset_manifests: Vec<DatasetManifest>,
    pub(crate) evaluation_runs: Vec<EvaluationRun>,
    pub(crate) model_adapter_versions: Vec<ModelAdapterVersion>,
    pub(crate) toolplane_records: Vec<ToolplaneProjectionRecord>,
}

pub(crate) struct ToolplaneProjectionRecord {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) data: Value,
    pub(crate) updated_at: String,
}

pub(crate) fn projection_record_key(kind: &str, id: &str) -> String {
    format!("{kind}:{id}")
}

pub(crate) fn append_event_on(
    conn: &Connection,
    aggregate_id: Uuid,
    event_type: &str,
    data: &Value,
) -> StoreResult<()> {
    conn.execute(
        "insert into events (aggregate_id, event_type, data, created_at) values (?1, ?2, ?3, ?4)",
        params![
            aggregate_id.to_string(),
            event_type,
            data.to_string(),
            Utc::now().to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub(crate) fn project_work_order_on(
    conn: &Connection,
    work_order: &WorkOrder,
    data: &Value,
) -> StoreResult<()> {
    conn.execute(
        "insert into work_orders (id, subject, status, data, updated_at) values (?1, ?2, ?3, ?4, ?5)
         on conflict(id) do update set subject=excluded.subject, status=excluded.status, data=excluded.data, updated_at=excluded.updated_at",
        params![
            work_order.id.to_string(),
            work_order.subject,
            format!("{:?}", work_order.status),
            data.to_string(),
            work_order.updated_at.to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub(crate) fn project_lease_on(conn: &Connection, lease: &Lease, data: &Value) -> StoreResult<()> {
    conn.execute(
        "insert into leases (work_order_id, holder, expires_at, data, updated_at) values (?1, ?2, ?3, ?4, ?5)
         on conflict(work_order_id, holder) do update set expires_at=excluded.expires_at, data=excluded.data, updated_at=excluded.updated_at",
        params![
            lease.work_order_id.to_string(),
            lease.holder,
            lease.expires_at.to_rfc3339(),
            data.to_string(),
            projection_updated_at(data, &lease.expires_at.to_rfc3339()),
        ],
    )?;
    Ok(())
}

pub(crate) fn project_approval_on(
    conn: &Connection,
    approval: &Approval,
    data: &Value,
) -> StoreResult<()> {
    conn.execute(
        "insert into approvals (work_order_id, approver, expires_at, decision, data, updated_at) values (?1, ?2, ?3, ?4, ?5, ?6)
         on conflict(work_order_id, approver) do update set expires_at=excluded.expires_at, decision=excluded.decision, data=excluded.data, updated_at=excluded.updated_at",
        params![
            approval.work_order_id.to_string(),
            approval.approver,
            approval.expires_at.to_rfc3339(),
            approval.decision.map(|decision| format!("{decision:?}")),
            data.to_string(),
            projection_updated_at(data, &approval.expires_at.to_rfc3339()),
        ],
    )?;
    Ok(())
}

fn projection_updated_at(data: &Value, persisted_time: &str) -> String {
    for key in [
        "updatedAt",
        "observedAt",
        "createdAt",
        "updated_at",
        "observed_at",
        "created_at",
    ] {
        if let Some(value) = data.get(key).and_then(Value::as_str) {
            return value.to_owned();
        }
    }
    persisted_time.to_owned()
}

pub(crate) fn project_approval_challenge_on(
    conn: &Connection,
    challenge: &ApprovalChallenge,
    data: &Value,
) -> StoreResult<()> {
    conn.execute(
        "insert into approval_challenges (id, work_order_id, approver, channel, target_user_id, target_chat_id, token_hash, expires_at, state, data, updated_at) values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         on conflict(id) do update set expires_at=excluded.expires_at, state=excluded.state, data=excluded.data, updated_at=excluded.updated_at",
        params![
            challenge.id.to_string(),
            challenge.work_order_id.to_string(),
            challenge.approver,
            format!("{:?}", challenge.channel),
            challenge.target_user_id,
            challenge.target_chat_id,
            challenge.token_hash,
            challenge.expires_at.to_rfc3339(),
            format!("{:?}", challenge.state),
            data.to_string(),
            challenge.updated_at.to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub(crate) fn project_evidence_on(
    conn: &Connection,
    work_order_id: Option<Uuid>,
    evidence: &Evidence,
    data: &Value,
) -> StoreResult<()> {
    conn.execute(
        "insert into evidence (work_order_id, kind, uri, data, captured_at) values (?1, ?2, ?3, ?4, ?5)",
        params![
            work_order_id.map(|id| id.to_string()),
            evidence.kind,
            evidence.uri,
            data.to_string(),
            evidence.captured_at.to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub(crate) fn project_work_order_evidence_on(
    conn: &Connection,
    work_order_id: Uuid,
    evidence: &Evidence,
) -> StoreResult<()> {
    let data = conn
        .query_row(
            "select data from work_orders where id = ?1",
            [work_order_id.to_string()],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    let Some(data) = data else {
        return Ok(());
    };
    let mut work_order: WorkOrder = serde_json::from_str(&data)?;
    if work_order
        .evidence
        .iter()
        .any(|item| item.uri == evidence.uri)
    {
        return Ok(());
    }
    work_order.evidence.push(evidence.clone());
    let data = serde_json::to_value(&work_order)?;
    project_work_order_on(conn, &work_order, &data)
}

pub(crate) fn project_adapter_health_on(
    conn: &Connection,
    health: &AdapterHealth,
    data: &Value,
) -> StoreResult<()> {
    conn.execute(
        "insert into adapter_health (name, health, endpoint, data, checked_at) values (?1, ?2, ?3, ?4, ?5)
         on conflict(name) do update set health=excluded.health, endpoint=excluded.endpoint, data=excluded.data, checked_at=excluded.checked_at",
        params![
            health.name,
            format!("{:?}", health.health),
            health.endpoint,
            data.to_string(),
            health.checked_at.to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub(crate) fn project_effect_on(
    conn: &Connection,
    effect: &EffectLedgerEntry,
    data: &Value,
) -> StoreResult<()> {
    conn.execute(
        "insert into effect_ledger (id, work_order_id, lease_holder, effect_kind, status, data, recorded_at) values (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         on conflict(id) do update set status=excluded.status, data=excluded.data, recorded_at=excluded.recorded_at",
        params![
            effect.id.to_string(),
            effect.work_order_id.to_string(),
            effect.lease_holder,
            effect.effect_kind,
            format!("{:?}", effect.status),
            data.to_string(),
            effect.recorded_at.to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub(crate) fn project_control_plane_on(
    conn: &Connection,
    id: Uuid,
    kind: &str,
    data: &Value,
    updated_at: &str,
) -> StoreResult<()> {
    let id = projection_record_key(kind, &id.to_string());
    conn.execute(
        "insert into control_plane_records (id, kind, data, updated_at) values (?1, ?2, ?3, ?4)
         on conflict(id) do update set kind=excluded.kind, data=excluded.data, updated_at=excluded.updated_at",
        params![id, kind, data.to_string(), updated_at],
    )?;
    Ok(())
}

pub(crate) fn project_toolplane_on(
    conn: &Connection,
    id: &str,
    kind: &str,
    data: &Value,
    updated_at: &str,
) -> StoreResult<()> {
    let id = projection_record_key(kind, id);
    conn.execute(
        "insert into toolplane_records (id, kind, data, updated_at) values (?1, ?2, ?3, ?4)
         on conflict(id) do update set kind=excluded.kind, data=excluded.data, updated_at=excluded.updated_at",
        params![id, kind, data.to_string(), updated_at],
    )?;
    Ok(())
}
