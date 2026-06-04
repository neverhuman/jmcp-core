use jmcp_domain::{
    AdapterHealth, Approval, ApprovalChallenge, AskResponse, AttentionPacket, CapabilityCard,
    EffectLedgerEntry, EscalationPacket, Evidence, IncidentRecord, InventoryCard,
    JailgunRegistration, Lease, MemoryContextPack, MemoryMaintenanceReport, MemoryProposal,
    MemoryQuarantineRecord, MemoryQuery, MemoryRecord, PlanDAG, ProcessObservation,
    PromotionDecision, ReplayCheckpoint, ToolCallPlan, ToolObservation, VoiceSession, WorkOrder,
};
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use crate::projection::{append_event_on, project_control_plane_on};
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
        self.get_json(
            "select data from control_plane_records where kind = ?1 and id = ?2",
            [
                "jailgun_registration".to_owned(),
                JailgunRegistration::record_id().to_string(),
            ],
        )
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

    pub fn list_replay_checkpoints(&self) -> StoreResult<Vec<ReplayCheckpoint>> {
        self.list_json("select data from replay_checkpoints order by created_at desc")
    }

    pub(crate) fn list_json<T>(&self, sql: &str) -> StoreResult<Vec<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut values = Vec::new();
        for row in rows {
            let data = row?;
            values.push(serde_json::from_str(&data)?);
        }
        Ok(values)
    }

    pub(crate) fn get_json<T, P>(&self, sql: &str, params: P) -> StoreResult<Option<T>>
    where
        T: serde::de::DeserializeOwned,
        P: rusqlite::Params,
    {
        let data: Option<String> = self
            .conn
            .query_row(sql, params, |row| row.get(0))
            .optional()?;
        data.map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(Into::into)
    }

    pub(crate) fn list_control_plane<T>(&self, kind: &str) -> StoreResult<Vec<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let mut stmt = self.conn.prepare(
            "select data from control_plane_records where kind = ?1 order by updated_at desc",
        )?;
        let rows = stmt.query_map([kind], |row| row.get::<_, String>(0))?;
        let mut values = Vec::new();
        for row in rows {
            let data = row?;
            values.push(serde_json::from_str(&data)?);
        }
        Ok(values)
    }

    pub(crate) fn record_control_plane<T>(
        &self,
        kind: &str,
        event_type: &str,
        record: &T,
    ) -> StoreResult<()>
    where
        T: serde::Serialize,
    {
        let data = serde_json::to_value(record)?;
        let id = record_id(&data)?;
        let updated_at = record_updated_at(&data)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, id, event_type, &data)?;
        project_control_plane_on(&tx, id, kind, &data, &updated_at)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn list_toolplane<T>(&self, kind: &str) -> StoreResult<Vec<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let mut stmt = self.conn.prepare(
            "select data from toolplane_records where kind = ?1 order by updated_at desc",
        )?;
        let rows = stmt.query_map([kind], |row| row.get::<_, String>(0))?;
        let mut values = Vec::new();
        for row in rows {
            let data = row?;
            values.push(serde_json::from_str(&data)?);
        }
        Ok(values)
    }

    pub(crate) fn get_toolplane<T>(&self, kind: &str, id: &str) -> StoreResult<Option<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let data: Option<String> = self
            .conn
            .query_row(
                "select data from toolplane_records where kind = ?1 and id = ?2",
                [kind, id],
                |row| row.get(0),
            )
            .optional()?;
        data.map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(Into::into)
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

    pub(crate) fn record_toolplane<T>(
        &self,
        kind: &str,
        event_type: &str,
        id: &str,
        record: &T,
    ) -> StoreResult<()>
    where
        T: serde::Serialize,
    {
        let data = serde_json::to_value(record)?;
        let updated_at = record_updated_at(&data)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, aggregate_id(id), event_type, &data)?;
        tx.execute(
            "insert into toolplane_records (id, kind, data, updated_at) values (?1, ?2, ?3, ?4)
             on conflict(id) do update set kind=excluded.kind, data=excluded.data, updated_at=excluded.updated_at",
            params![id, kind, data.to_string(), updated_at],
        )?;
        tx.commit()?;
        Ok(())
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

fn aggregate_id(id: &str) -> Uuid {
    Uuid::parse_str(id).unwrap_or_else(|_| Uuid::nil())
}

fn record_id(data: &serde_json::Value) -> StoreResult<Uuid> {
    let Some(id) = data.get("id").and_then(|value| value.as_str()) else {
        return Ok(Uuid::new_v4());
    };
    Ok(Uuid::parse_str(id)?)
}

fn record_updated_at(data: &serde_json::Value) -> StoreResult<String> {
    let Some(updated_at) = data
        .get("updatedAt")
        .and_then(|value| value.as_str())
        .or_else(|| data.get("updated_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("decidedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("decided_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("createdAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("created_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("openedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("opened_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("startedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("started_at").and_then(|value| value.as_str()))
    else {
        return Ok(chrono::Utc::now().to_rfc3339());
    };
    Ok(updated_at.to_owned())
}
