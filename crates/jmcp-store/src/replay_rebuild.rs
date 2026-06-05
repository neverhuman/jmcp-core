use crate::projection::{
    project_adapter_health_on, project_approval_challenge_on, project_approval_on,
    project_control_plane_on, project_effect_on, project_evidence_on, project_lease_on,
    project_toolplane_on, project_work_order_on, ReplayProjection,
};
use crate::{SqliteStore, StoreResult};
use chrono::Utc;
use jmcp_domain::ReplayCheckpoint;
use rusqlite::Connection;
use uuid::Uuid;

impl SqliteStore {
    pub fn rebuild_work_order_projection_from_events(&self) -> StoreResult<ReplayCheckpoint> {
        let projection = self.replay_projection()?;
        let tx = self.conn.unchecked_transaction()?;
        clear_projection_tables(&tx)?;
        apply_core_projection(&tx, &projection)?;
        apply_control_plane_projection(&tx, &projection)?;
        apply_toolplane_projection(&tx, &projection)?;
        let last_event_id = tx.query_row("select coalesce(max(id), 0) from events", [], |row| {
            row.get(0)
        })?;
        tx.commit()?;
        self.rebuild_memory_fts();

        let checkpoint = ReplayCheckpoint {
            id: Uuid::new_v4(),
            last_event_id,
            rebuilt_work_orders: projection.work_orders.len(),
            side_effects_reissued: false,
            created_at: Utc::now(),
        };
        self.record_replay_checkpoint(&checkpoint)
    }
}

fn clear_projection_tables(conn: &Connection) -> StoreResult<()> {
    conn.execute("delete from work_orders", [])?;
    conn.execute("delete from leases", [])?;
    conn.execute("delete from approvals", [])?;
    conn.execute("delete from approval_challenges", [])?;
    conn.execute("delete from evidence", [])?;
    conn.execute("delete from adapter_health", [])?;
    conn.execute("delete from effect_ledger", [])?;
    conn.execute("delete from control_plane_records", [])?;
    conn.execute("delete from toolplane_records", [])?;
    Ok(())
}

fn apply_core_projection(conn: &Connection, projection: &ReplayProjection) -> StoreResult<()> {
    for work_order in projection.work_orders.values() {
        let data = serde_json::to_value(work_order)?;
        project_work_order_on(conn, work_order, &data)?;
    }
    for lease in &projection.leases {
        let data = serde_json::to_value(lease)?;
        project_lease_on(conn, lease, &data)?;
    }
    for approval in &projection.approvals {
        let data = serde_json::to_value(approval)?;
        project_approval_on(conn, approval, &data)?;
    }
    for challenge in &projection.approval_challenges {
        let data = serde_json::to_value(challenge)?;
        project_approval_challenge_on(conn, challenge, &data)?;
    }
    for (work_order_id, evidence) in &projection.evidence {
        let data = serde_json::to_value(evidence)?;
        project_evidence_on(conn, *work_order_id, evidence, &data)?;
    }
    for health in &projection.adapter_health {
        let data = serde_json::to_value(health)?;
        project_adapter_health_on(conn, health, &data)?;
    }
    for effect in &projection.effects {
        let data = serde_json::to_value(effect)?;
        project_effect_on(conn, effect, &data)?;
    }
    Ok(())
}

fn apply_control_plane_projection(
    conn: &Connection,
    projection: &ReplayProjection,
) -> StoreResult<()> {
    for session in &projection.voice_sessions {
        let data = serde_json::to_value(session)?;
        project_control_plane_on(
            conn,
            session.id,
            "voice_session",
            &data,
            &session.updated_at.to_rfc3339(),
        )?;
    }
    for packet in &projection.attention_packets {
        let data = serde_json::to_value(packet)?;
        project_control_plane_on(
            conn,
            packet.id,
            "attention_packet",
            &data,
            &packet.updated_at.to_rfc3339(),
        )?;
    }
    for record in &projection.memory_records {
        let data = serde_json::to_value(record)?;
        project_control_plane_on(
            conn,
            record.id,
            "memory_record",
            &data,
            &record.updated_at.to_rfc3339(),
        )?;
    }
    apply_control_plane_tail(conn, projection)
}

fn apply_control_plane_tail(conn: &Connection, projection: &ReplayProjection) -> StoreResult<()> {
    for card in &projection.inventory_cards {
        let data = serde_json::to_value(card)?;
        project_control_plane_on(
            conn,
            card.id,
            "inventory_card",
            &data,
            &Utc::now().to_rfc3339(),
        )?;
    }
    for decision in &projection.promotion_decisions {
        let data = serde_json::to_value(decision)?;
        project_control_plane_on(
            conn,
            decision.id,
            "promotion_decision",
            &data,
            &decision.decided_at.to_rfc3339(),
        )?;
    }
    for incident in &projection.incident_records {
        let data = serde_json::to_value(incident)?;
        project_control_plane_on(
            conn,
            incident.id,
            "incident_record",
            &data,
            &incident.updated_at.to_rfc3339(),
        )?;
    }
    for registration in &projection.jailgun_registrations {
        let data = serde_json::to_value(registration)?;
        project_control_plane_on(
            conn,
            registration.id,
            "jailgun_registration",
            &data,
            &registration.updated_at.to_rfc3339(),
        )?;
    }
    for turn in &projection.voice_turn_records {
        let data = serde_json::to_value(turn)?;
        project_control_plane_on(
            conn,
            turn.id,
            "voice_turn_record",
            &data,
            &turn.updated_at.to_rfc3339(),
        )?;
    }
    for entry in &projection.voice_lexicon_entries {
        let data = serde_json::to_value(entry)?;
        project_control_plane_on(
            conn,
            entry.id,
            "voice_lexicon_entry",
            &data,
            &entry.updated_at.to_rfc3339(),
        )?;
    }
    for candidate in &projection.fine_tune_candidates {
        let data = serde_json::to_value(candidate)?;
        project_control_plane_on(
            conn,
            candidate.id,
            "fine_tune_candidate",
            &data,
            &candidate.created_at.to_rfc3339(),
        )?;
    }
    for manifest in &projection.dataset_manifests {
        let data = serde_json::to_value(manifest)?;
        project_control_plane_on(
            conn,
            manifest.id,
            "dataset_manifest",
            &data,
            &manifest.created_at.to_rfc3339(),
        )?;
    }
    for run in &projection.evaluation_runs {
        let data = serde_json::to_value(run)?;
        project_control_plane_on(
            conn,
            run.id,
            "evaluation_run",
            &data,
            &run.created_at.to_rfc3339(),
        )?;
    }
    for version in &projection.model_adapter_versions {
        let data = serde_json::to_value(version)?;
        project_control_plane_on(
            conn,
            version.id,
            "model_adapter_version",
            &data,
            &version.created_at.to_rfc3339(),
        )?;
    }
    Ok(())
}

fn apply_toolplane_projection(conn: &Connection, projection: &ReplayProjection) -> StoreResult<()> {
    for record in &projection.toolplane_records {
        project_toolplane_on(
            conn,
            &record.id,
            &record.kind,
            &record.data,
            &record.updated_at,
        )?;
    }
    Ok(())
}
