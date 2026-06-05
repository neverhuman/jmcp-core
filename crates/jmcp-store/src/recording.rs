use crate::projection::{
    append_event_on, project_adapter_health_on, project_approval_challenge_on, project_approval_on,
    project_effect_on, project_evidence_on, project_lease_on, project_work_order_evidence_on,
    project_work_order_on,
};
use crate::{SqliteStore, StoreResult};
use jmcp_domain::{
    AdapterHealth, AgentSession, AgentSessionFrame, Approval, ApprovalChallenge, AskResponse,
    AttentionPacket, CapabilityCard, DatasetManifest, EffectLedgerEntry, EscalationPacket,
    EvaluationRun, Evidence, FineTuneCandidate, IncidentRecord, InventoryCard, JailgunRegistration,
    Lease, MemoryContextPack, MemoryMaintenanceReport, MemoryProposal, MemoryQuarantineRecord,
    MemoryRecord, ModelAdapterVersion, PersonaCapsule, PlanDAG, ProcessObservation,
    PromotionDecision, ReplayCheckpoint, ToolCallPlan, ToolObservation, VoiceBrainSession,
    VoiceLexiconEntry, VoiceSession, VoiceTurnRecord, WorkOrder,
};
use rusqlite::params;
use uuid::Uuid;

impl SqliteStore {
    pub fn append_work_order(&self, event_type: &str, work_order: &WorkOrder) -> StoreResult<()> {
        let data = serde_json::to_value(work_order)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, work_order.id, event_type, &data)?;
        project_work_order_on(&tx, work_order, &data)?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_lease(&self, lease: &Lease) -> StoreResult<()> {
        let data = serde_json::to_value(lease)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, lease.work_order_id, "lease.granted", &data)?;
        project_lease_on(&tx, lease, &data)?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_approval(&self, approval: &Approval) -> StoreResult<()> {
        let data = serde_json::to_value(approval)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, approval.work_order_id, "approval.recorded", &data)?;
        project_approval_on(&tx, approval, &data)?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_approval_challenge(&self, challenge: &ApprovalChallenge) -> StoreResult<()> {
        let data = serde_json::to_value(challenge)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(
            &tx,
            challenge.work_order_id,
            "approval.challenge.recorded",
            &data,
        )?;
        project_approval_challenge_on(&tx, challenge, &data)?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_evidence(
        &self,
        work_order_id: Option<Uuid>,
        evidence: &Evidence,
    ) -> StoreResult<()> {
        let data = serde_json::to_value(evidence)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(
            &tx,
            work_order_id.unwrap_or_else(Uuid::nil),
            "evidence.recorded",
            &data,
        )?;
        project_evidence_on(&tx, work_order_id, evidence, &data)?;
        if let Some(work_order_id) = work_order_id {
            project_work_order_evidence_on(&tx, work_order_id, evidence)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn record_adapter_health(&self, health: &AdapterHealth) -> StoreResult<()> {
        let data = serde_json::to_value(health)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, Uuid::new_v4(), "adapter.health.reported", &data)?;
        project_adapter_health_on(&tx, health, &data)?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_effect(&self, effect: &EffectLedgerEntry) -> StoreResult<()> {
        let data = serde_json::to_value(effect)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, effect.work_order_id, "effect.recorded", &data)?;
        project_effect_on(&tx, effect, &data)?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_voice_session(&self, session: &VoiceSession) -> StoreResult<()> {
        self.record_control_plane("voice_session", "voice.session.recorded", session)
    }

    pub fn record_attention_packet(&self, packet: &AttentionPacket) -> StoreResult<()> {
        self.record_control_plane("attention_packet", "attention.packet.recorded", packet)
    }

    pub fn record_memory_record(&self, record: &MemoryRecord) -> StoreResult<()> {
        self.record_control_plane("memory_record", "memory.recorded", record)?;
        self.index_memory_record(record);
        Ok(())
    }

    pub fn record_inventory_card(&self, card: &InventoryCard) -> StoreResult<()> {
        self.record_control_plane("inventory_card", "inventory.card.recorded", card)
    }

    pub fn record_promotion_decision(&self, decision: &PromotionDecision) -> StoreResult<()> {
        self.record_control_plane(
            "promotion_decision",
            "promotion.decision.recorded",
            decision,
        )
    }

    pub fn record_incident_record(&self, incident: &IncidentRecord) -> StoreResult<()> {
        self.record_control_plane("incident_record", "incident.recorded", incident)
    }

    pub fn record_jailgun_registration(
        &self,
        registration: &JailgunRegistration,
    ) -> StoreResult<()> {
        self.record_control_plane(
            "jailgun_registration",
            "jailgun.registration.recorded",
            registration,
        )
    }

    pub fn record_voice_turn_record(&self, turn: &VoiceTurnRecord) -> StoreResult<()> {
        self.record_control_plane("voice_turn_record", "voice.turn.recorded", turn)
    }

    pub fn record_voice_lexicon_entry(&self, entry: &VoiceLexiconEntry) -> StoreResult<()> {
        self.record_control_plane("voice_lexicon_entry", "voice.lexicon.recorded", entry)
    }

    pub fn record_voice_brain_session(&self, session: &VoiceBrainSession) -> StoreResult<()> {
        self.record_control_plane(
            "voice_brain_session",
            "voice.brain.session.recorded",
            session,
        )
    }

    pub fn record_persona_capsule(&self, capsule: &PersonaCapsule) -> StoreResult<()> {
        self.record_control_plane("persona_capsule", "voice.brain.persona.recorded", capsule)
    }

    pub fn record_fine_tune_candidate(&self, candidate: &FineTuneCandidate) -> StoreResult<()> {
        self.record_control_plane(
            "fine_tune_candidate",
            "finetune.candidate.recorded",
            candidate,
        )
    }

    pub fn record_dataset_manifest(&self, manifest: &DatasetManifest) -> StoreResult<()> {
        self.record_control_plane("dataset_manifest", "finetune.dataset.recorded", manifest)
    }

    pub fn record_evaluation_run(&self, run: &EvaluationRun) -> StoreResult<()> {
        self.record_control_plane("evaluation_run", "finetune.evaluation.recorded", run)
    }

    pub fn record_model_adapter_version(&self, version: &ModelAdapterVersion) -> StoreResult<()> {
        self.record_control_plane(
            "model_adapter_version",
            "finetune.model_adapter.recorded",
            version,
        )
    }

    pub fn record_capability_card(&self, card: &CapabilityCard) -> StoreResult<()> {
        self.record_toolplane(
            "capability_card",
            "capability.card.recorded",
            &card.id,
            card,
        )
    }

    pub fn record_tool_call_plan(&self, plan: &ToolCallPlan) -> StoreResult<()> {
        self.record_toolplane(
            "tool_call_plan",
            "tool.call.planned",
            &plan.id.to_string(),
            plan,
        )
    }

    pub fn record_tool_observation(&self, observation: &ToolObservation) -> StoreResult<()> {
        self.record_toolplane(
            "tool_observation",
            "tool.observation.recorded",
            &observation.id.to_string(),
            observation,
        )
    }

    pub fn record_plan_dag(&self, plan: &PlanDAG) -> StoreResult<()> {
        self.record_toolplane("plan_dag", "plan.dag.recorded", &plan.id.to_string(), plan)
    }

    pub fn record_ask_response(&self, response: &AskResponse) -> StoreResult<()> {
        self.record_toolplane(
            "ask_response",
            "ask.response.recorded",
            &response.id.to_string(),
            response,
        )
    }

    pub fn record_escalation_packet(&self, packet: &EscalationPacket) -> StoreResult<()> {
        self.record_toolplane(
            "escalation_packet",
            "escalation.packet.recorded",
            &packet.id.to_string(),
            packet,
        )
    }

    pub fn record_memory_proposal(&self, proposal: &MemoryProposal) -> StoreResult<()> {
        self.record_toolplane(
            "memory_proposal",
            "memory.proposal.recorded",
            &proposal.id.to_string(),
            proposal,
        )
    }

    pub fn record_memory_quarantine(&self, record: &MemoryQuarantineRecord) -> StoreResult<()> {
        self.record_toolplane(
            "memory_quarantine",
            "memory.quarantine.recorded",
            &record.id.to_string(),
            record,
        )
    }

    pub fn record_memory_context_pack(&self, pack: &MemoryContextPack) -> StoreResult<()> {
        self.record_toolplane(
            "memory_context_pack",
            "memory.context_pack.recorded",
            &pack.id.to_string(),
            pack,
        )
    }

    pub fn record_memory_maintenance_report(
        &self,
        report: &MemoryMaintenanceReport,
    ) -> StoreResult<()> {
        self.record_toolplane(
            "memory_maintenance_report",
            "memory.maintenance.recorded",
            &report.id.to_string(),
            report,
        )
    }

    pub fn record_process_observation(&self, observation: &ProcessObservation) -> StoreResult<()> {
        self.record_toolplane(
            "process_observation",
            "process.observation.recorded",
            &observation.id.to_string(),
            observation,
        )
    }

    pub fn record_agent_session(&self, session: &AgentSession) -> StoreResult<()> {
        self.record_toolplane(
            "agent_session",
            "agent.session.recorded",
            &session.id.to_string(),
            session,
        )
    }

    pub fn record_agent_session_frame(&self, frame: &AgentSessionFrame) -> StoreResult<()> {
        self.record_toolplane(
            "agent_session_frame",
            "agent.session.frame.recorded",
            &frame.id.to_string(),
            frame,
        )
    }

    pub fn record_replay_checkpoint(
        &self,
        checkpoint: &ReplayCheckpoint,
    ) -> StoreResult<ReplayCheckpoint> {
        let data = serde_json::to_value(checkpoint)?;
        self.conn.execute(
            "insert into replay_checkpoints (id, last_event_id, data, created_at) values (?1, ?2, ?3, ?4)
             on conflict(id) do update set last_event_id=excluded.last_event_id, data=excluded.data, created_at=excluded.created_at",
            params![
                checkpoint.id.to_string(),
                checkpoint.last_event_id,
                data.to_string(),
                checkpoint.created_at.to_rfc3339(),
            ],
        )?;
        Ok(checkpoint.clone())
    }
}
