use jmcp_domain::{
    AdapterHealth, AgentSession, AgentSessionFrame, Approval, ApprovalChallenge, AskResponse,
    AttentionPacket, CapabilityCard, DatasetManifest, EffectLedgerEntry, EscalationPacket,
    EvaluationRun, Evidence, FineTuneCandidate, IncidentRecord, InventoryCard, JailgunRegistration,
    Lease, MemoryContextPack, MemoryMaintenanceReport, MemoryProposal, MemoryQuarantineRecord,
    MemoryQuery, MemoryRecord, ModelAdapterVersion, PersonaCapsule, PlanDAG, ProcessObservation,
    PromotionDecision, ReplayCheckpoint, ToolCallPlan, ToolObservation, VoiceBrainSession,
    VoiceLexiconEntry, VoiceSession, VoiceTurnRecord, WorkOrder,
};
use uuid::Uuid;

use crate::projection::projection_record_key;
use crate::{SqliteStore, StoreResult};

impl SqliteStore {
    pub fn list_work_orders(&self) -> StoreResult<Vec<WorkOrder>> {
        self.list_json("select data from work_orders order by updated_at desc")
    }

    pub fn get_work_order(&self, id: Uuid) -> StoreResult<Option<WorkOrder>> {
        self.get_json(
            "select data from work_orders where id = ?1",
            [id.to_string()],
        )
    }

    pub fn list_voice_brain_sessions(&self) -> StoreResult<Vec<VoiceBrainSession>> {
        self.list_control_plane("voice_brain_session")
    }

    pub fn get_voice_brain_session(&self, id: Uuid) -> StoreResult<Option<VoiceBrainSession>> {
        self.get_control_plane("voice_brain_session", &id.to_string())
    }

    pub fn list_persona_capsules(&self) -> StoreResult<Vec<PersonaCapsule>> {
        self.list_control_plane("persona_capsule")
    }

    pub fn get_persona_capsule(&self, id: Uuid) -> StoreResult<Option<PersonaCapsule>> {
        self.get_control_plane("persona_capsule", &id.to_string())
    }

    pub fn list_leases(&self) -> StoreResult<Vec<Lease>> {
        self.list_json("select data from leases order by updated_at desc")
    }

    pub fn list_approvals(&self) -> StoreResult<Vec<Approval>> {
        self.list_json("select data from approvals order by updated_at desc")
    }

    pub fn get_approval(
        &self,
        work_order_id: Uuid,
        approver: &str,
    ) -> StoreResult<Option<Approval>> {
        self.get_json(
            "select data from approvals where work_order_id = ?1 and approver = ?2",
            [work_order_id.to_string(), approver.to_owned()],
        )
    }

    pub fn list_approval_challenges(&self) -> StoreResult<Vec<ApprovalChallenge>> {
        self.list_json("select data from approval_challenges order by updated_at desc")
    }

    pub fn approval_challenge_by_token_hash(
        &self,
        token_hash: &str,
    ) -> StoreResult<Option<ApprovalChallenge>> {
        self.get_json(
            "select data from approval_challenges where token_hash = ?1",
            [token_hash.to_owned()],
        )
    }

    pub fn list_evidence(&self) -> StoreResult<Vec<Evidence>> {
        self.list_json("select data from evidence order by captured_at desc")
    }

    pub fn list_adapter_health(&self) -> StoreResult<Vec<AdapterHealth>> {
        self.list_json("select data from adapter_health order by checked_at desc")
    }

    pub fn list_effects(&self) -> StoreResult<Vec<EffectLedgerEntry>> {
        self.list_json("select data from effect_ledger order by recorded_at desc")
    }

    pub fn list_voice_sessions(&self) -> StoreResult<Vec<VoiceSession>> {
        self.list_control_plane("voice_session")
    }

    pub fn list_attention_packets(&self) -> StoreResult<Vec<AttentionPacket>> {
        self.list_control_plane("attention_packet")
    }

    pub fn list_memory_records(&self) -> StoreResult<Vec<MemoryRecord>> {
        self.list_control_plane("memory_record")
    }

    pub fn search_memory_records(&self, query: &MemoryQuery) -> StoreResult<Vec<MemoryRecord>> {
        if let Some(fts_query) = memory_fts_query(&query.query) {
            if self.memory_fts_available() {
                if let Ok(records) = self.search_memory_records_fts(&fts_query, query) {
                    if !records.is_empty() {
                        return Ok(records);
                    }
                }
            }
        }
        self.search_memory_records_substring(query)
    }

    pub fn list_inventory_cards(&self) -> StoreResult<Vec<InventoryCard>> {
        self.list_control_plane("inventory_card")
    }

    pub fn list_promotion_decisions(&self) -> StoreResult<Vec<PromotionDecision>> {
        self.list_control_plane("promotion_decision")
    }

    pub fn list_incident_records(&self) -> StoreResult<Vec<IncidentRecord>> {
        self.list_control_plane("incident_record")
    }

    pub fn jailgun_registration(&self) -> StoreResult<Option<JailgunRegistration>> {
        let id = projection_record_key(
            "jailgun_registration",
            &JailgunRegistration::record_id().to_string(),
        );
        self.get_json(
            "select data from control_plane_records where kind = ?1 and id = ?2",
            ["jailgun_registration".to_owned(), id],
        )
    }

    pub fn list_voice_turn_records(&self) -> StoreResult<Vec<VoiceTurnRecord>> {
        self.list_control_plane("voice_turn_record")
    }

    pub fn get_voice_turn_record(&self, id: Uuid) -> StoreResult<Option<VoiceTurnRecord>> {
        self.get_control_plane("voice_turn_record", &id.to_string())
    }

    pub fn list_voice_lexicon_entries(&self) -> StoreResult<Vec<VoiceLexiconEntry>> {
        self.list_control_plane("voice_lexicon_entry")
    }

    pub fn list_fine_tune_candidates(&self) -> StoreResult<Vec<FineTuneCandidate>> {
        self.list_control_plane("fine_tune_candidate")
    }

    pub fn list_dataset_manifests(&self) -> StoreResult<Vec<DatasetManifest>> {
        self.list_control_plane("dataset_manifest")
    }

    pub fn list_evaluation_runs(&self) -> StoreResult<Vec<EvaluationRun>> {
        self.list_control_plane("evaluation_run")
    }

    pub fn list_model_adapter_versions(&self) -> StoreResult<Vec<ModelAdapterVersion>> {
        self.list_control_plane("model_adapter_version")
    }

    pub fn list_capability_cards(&self) -> StoreResult<Vec<CapabilityCard>> {
        self.list_toolplane("capability_card")
    }

    pub fn get_capability_card(&self, id: &str) -> StoreResult<Option<CapabilityCard>> {
        self.get_toolplane("capability_card", id)
    }

    pub fn list_tool_call_plans(&self) -> StoreResult<Vec<ToolCallPlan>> {
        self.list_toolplane("tool_call_plan")
    }

    pub fn list_tool_observations(&self) -> StoreResult<Vec<ToolObservation>> {
        self.list_toolplane("tool_observation")
    }

    pub fn list_plan_dags(&self) -> StoreResult<Vec<PlanDAG>> {
        self.list_toolplane("plan_dag")
    }

    pub fn get_plan_dag(&self, id: Uuid) -> StoreResult<Option<PlanDAG>> {
        self.get_toolplane("plan_dag", &id.to_string())
    }

    pub fn list_ask_responses(&self) -> StoreResult<Vec<AskResponse>> {
        self.list_toolplane("ask_response")
    }

    pub fn list_escalation_packets(&self) -> StoreResult<Vec<EscalationPacket>> {
        self.list_toolplane("escalation_packet")
    }

    pub fn list_memory_proposals(&self) -> StoreResult<Vec<MemoryProposal>> {
        self.list_toolplane("memory_proposal")
    }

    pub fn list_memory_quarantines(&self) -> StoreResult<Vec<MemoryQuarantineRecord>> {
        self.list_toolplane("memory_quarantine")
    }

    pub fn list_memory_context_packs(&self) -> StoreResult<Vec<MemoryContextPack>> {
        self.list_toolplane("memory_context_pack")
    }

    pub fn list_memory_maintenance_reports(&self) -> StoreResult<Vec<MemoryMaintenanceReport>> {
        self.list_toolplane("memory_maintenance_report")
    }

    pub fn list_process_observations(&self) -> StoreResult<Vec<ProcessObservation>> {
        self.list_toolplane("process_observation")
    }

    pub fn list_agent_sessions(&self) -> StoreResult<Vec<AgentSession>> {
        self.list_toolplane("agent_session")
    }

    pub fn get_agent_session(&self, id: Uuid) -> StoreResult<Option<AgentSession>> {
        self.get_toolplane("agent_session", &id.to_string())
    }

    pub fn list_agent_session_frames(
        &self,
        session_id: Uuid,
    ) -> StoreResult<Vec<AgentSessionFrame>> {
        let mut frames = self
            .list_toolplane::<AgentSessionFrame>("agent_session_frame")?
            .into_iter()
            .filter(|frame| frame.session_id == session_id)
            .collect::<Vec<_>>();
        frames.sort_by_key(|frame| (frame.seq, frame.observed_at));
        Ok(frames)
    }

    pub fn list_replay_checkpoints(&self) -> StoreResult<Vec<ReplayCheckpoint>> {
        self.list_json("select data from replay_checkpoints order by created_at desc")
    }

    fn search_memory_records_fts(
        &self,
        fts_query: &str,
        query: &MemoryQuery,
    ) -> StoreResult<Vec<MemoryRecord>> {
        let mut stmt = self.conn.prepare(
            "select c.data
             from memory_records_fts f
             join control_plane_records c on c.id = f.id
             where c.kind = 'memory_record' and memory_records_fts match ?1
             order by c.updated_at desc",
        )?;
        let rows = stmt.query_map([fts_query], |row| row.get::<_, String>(0))?;
        let mut records = Vec::new();
        for row in rows {
            let data = row?;
            let record = serde_json::from_str::<MemoryRecord>(&data)?;
            if memory_record_matches_filters(&record, query) {
                records.push(record);
            }
        }
        records.truncate(memory_query_limit(query));
        Ok(records)
    }

    fn search_memory_records_substring(
        &self,
        query: &MemoryQuery,
    ) -> StoreResult<Vec<MemoryRecord>> {
        let needle = query.query.to_lowercase();
        let mut records = self
            .list_memory_records()?
            .into_iter()
            .filter(|record| {
                memory_record_matches_filters(record, query)
                    && (needle.is_empty()
                        || record.lesson.to_lowercase().contains(&needle)
                        || record.scope.to_lowercase().contains(&needle))
            })
            .collect::<Vec<_>>();
        records.truncate(memory_query_limit(query));
        Ok(records)
    }
}

fn memory_record_matches_filters(record: &MemoryRecord, query: &MemoryQuery) -> bool {
    let scope_match = query
        .scope
        .as_ref()
        .map(|scope| record.scope == *scope)
        .unwrap_or(true);
    let state_match = query.states.is_empty() || query.states.contains(&record.state);
    scope_match && state_match
}

fn memory_query_limit(query: &MemoryQuery) -> usize {
    query.limit.unwrap_or(50).min(100)
}

fn memory_fts_query(query: &str) -> Option<String> {
    let terms = query
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(|term| format!("{term}*"))
        .collect::<Vec<_>>();
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}
