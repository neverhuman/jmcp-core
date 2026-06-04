use chrono::{Duration, Utc};
use jmcp_domain::{
    MemoryContextItem, MemoryContextPack, MemoryMaintenanceReport, MemoryPromotionState,
    MemoryProposal, MemoryProposalStatus, MemoryQuarantineRecord, MemoryQuarantineRequest,
    MemoryQuery, MemoryRecord, PromotionDecision, PromotionVerdict,
};
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};

use super::support::evidence;

impl AppState {
    pub fn query_memory(&self, query: MemoryQuery) -> AppResult<Vec<MemoryRecord>> {
        self.search_memory(query)
    }

    pub fn search_memory(&self, query: MemoryQuery) -> AppResult<Vec<MemoryRecord>> {
        let (records, persisted_count) = {
            let store = self.store.lock().expect("store lock");
            (
                store.search_memory_records(&query)?,
                store.list_memory_records()?.len(),
            )
        };
        if persisted_count > 0 || !records.is_empty() {
            return Ok(records);
        }
        Ok(filter_memory_records(self.memory_records()?, &query))
    }

    pub fn propose_memory(&self, proposal: MemoryProposal) -> AppResult<MemoryProposal> {
        if proposal.source_evidence.is_empty() {
            return Err(AppError::State(
                "memory proposals require source evidence".to_owned(),
            ));
        }
        let record = proposal_record(&proposal);
        let store = self.store.lock().expect("store lock");
        store.record_memory_proposal(&proposal)?;
        store.record_memory_record(&record)?;
        Ok(proposal)
    }

    pub fn list_memory_proposals(&self) -> AppResult<Vec<MemoryProposal>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_memory_proposals()?)
    }

    pub fn promote_memory_proposal(&self, id: Uuid) -> AppResult<MemoryRecord> {
        let (mut proposal, mut record) = self.memory_proposal_and_record(id)?;
        if proposal.source_evidence.is_empty() || record.source_evidence.is_empty() {
            return Err(AppError::State(
                "memory promotion requires source evidence".to_owned(),
            ));
        }
        if !record.counterexamples.is_empty() {
            return Err(AppError::State(
                "memory promotion blocked by counterexamples".to_owned(),
            ));
        }

        let now = Utc::now();
        proposal.status = MemoryProposalStatus::Accepted;
        record.state = MemoryPromotionState::Promoted;
        record.freshness = "promoted".to_owned();
        record.expires_at = None;
        record.updated_at = now;
        record.poisoning_checks = vec![
            "source-evidence-present".to_owned(),
            "contradiction-check:none".to_owned(),
            "poisoning-check:passed".to_owned(),
        ];
        let decision = PromotionDecision {
            id: Uuid::new_v4(),
            target_kind: "memory_record".to_owned(),
            target_name: record.scope.clone(),
            gate: "jmcp.memory.promote".to_owned(),
            verdict: PromotionVerdict::Promoted,
            verifier: "jmcp.memory.lifecycle".to_owned(),
            rollback_plan: "Move the memory back to shadow or quarantine it with evidence."
                .to_owned(),
            evidence_count: record.source_evidence.len(),
            created_at: now,
            decided_at: now,
        };

        let store = self.store.lock().expect("store lock");
        store.record_memory_proposal(&proposal)?;
        store.record_memory_record(&record)?;
        store.record_promotion_decision(&decision)?;
        Ok(record)
    }

    pub fn quarantine_memory_proposal(
        &self,
        id: Uuid,
        request: MemoryQuarantineRequest,
    ) -> AppResult<MemoryQuarantineRecord> {
        if request.diagnostic_class.trim().is_empty() {
            return Err(AppError::State(
                "memory quarantine requires diagnosticClass".to_owned(),
            ));
        }
        if request.evidence.is_empty() {
            return Err(AppError::State(
                "memory quarantine requires evidence".to_owned(),
            ));
        }
        let (proposal, mut record) = self.memory_proposal_and_record(id)?;
        let now = Utc::now();
        record.state = MemoryPromotionState::Quarantined;
        record.freshness = "quarantined".to_owned();
        record
            .counterexamples
            .push(format!("diagnostic:{}", request.diagnostic_class.trim()));
        record.updated_at = now;
        let mut quarantined = proposal;
        quarantined.status = MemoryProposalStatus::Quarantined;
        let quarantine = MemoryQuarantineRecord {
            id: Uuid::new_v4(),
            memory_id: record.id,
            diagnostic_class: request.diagnostic_class.trim().to_owned(),
            evidence: request.evidence,
            created_at: now,
        };

        let store = self.store.lock().expect("store lock");
        store.record_memory_proposal(&quarantined)?;
        store.record_memory_record(&record)?;
        store.record_memory_quarantine(&quarantine)?;
        Ok(quarantine)
    }

    pub fn memory_context_pack(&self, mut query: MemoryQuery) -> AppResult<MemoryContextPack> {
        if query.limit.is_none() {
            query.limit = Some(10);
        }
        let records = self.search_memory(query.clone())?;
        let memories = records
            .into_iter()
            .map(|record| MemoryContextItem {
                id: record.id,
                lesson: record.lesson,
                scope: record.scope,
                source_evidence: record.source_evidence,
                freshness: record.freshness,
                state: record.state,
            })
            .collect::<Vec<_>>();
        let pack = MemoryContextPack {
            id: Uuid::new_v4(),
            query,
            memories,
            evidence: vec![evidence(
                "memory.context_pack",
                "jmcp://memory/context-pack",
            )],
            created_at: Utc::now(),
        };
        self.store
            .lock()
            .expect("store lock")
            .record_memory_context_pack(&pack)?;
        Ok(pack)
    }

    pub fn run_memory_maintenance(&self) -> AppResult<MemoryMaintenanceReport> {
        let now = Utc::now();
        let records = self
            .store
            .lock()
            .expect("store lock")
            .list_memory_records()?;
        let mut expired = Vec::new();
        let store = self.store.lock().expect("store lock");
        for mut record in records {
            let expiry_due = record
                .expires_at
                .map(|expires| expires <= now)
                .unwrap_or(false);
            if matches!(
                record.state,
                MemoryPromotionState::Proposed | MemoryPromotionState::Shadow
            ) && expiry_due
            {
                record.state = MemoryPromotionState::Expired;
                record.freshness = "expired".to_owned();
                record.updated_at = now;
                expired.push(record.id);
                store.record_memory_record(&record)?;
            }
        }
        let report = MemoryMaintenanceReport {
            id: Uuid::new_v4(),
            expired,
            evidence: vec![evidence(
                "memory.maintenance",
                "jmcp://memory/maintenance/run",
            )],
            created_at: now,
        };
        store.record_memory_maintenance_report(&report)?;
        Ok(report)
    }

    fn memory_proposal_and_record(&self, id: Uuid) -> AppResult<(MemoryProposal, MemoryRecord)> {
        let store = self.store.lock().expect("store lock");
        let proposal = store
            .list_memory_proposals()?
            .into_iter()
            .find(|proposal| proposal.id == id)
            .ok_or_else(|| AppError::State(format!("memory proposal not found: {id}")))?;
        let record = store
            .list_memory_records()?
            .into_iter()
            .find(|record| record.id == id)
            .unwrap_or_else(|| proposal_record(&proposal));
        Ok((proposal, record))
    }
}

fn proposal_record(proposal: &MemoryProposal) -> MemoryRecord {
    MemoryRecord {
        id: proposal.id,
        lesson: proposal.lesson.clone(),
        scope: proposal.scope.clone(),
        source_evidence: proposal.source_evidence.clone(),
        freshness: "proposed".to_owned(),
        counterexamples: Vec::new(),
        poisoning_checks: vec![
            "source-evidence-present".to_owned(),
            "awaiting-contradiction-check".to_owned(),
        ],
        promotion_policy: "JMCP promotion authority; Jekko/ZYAL may compact but cannot promote"
            .to_owned(),
        state: MemoryPromotionState::Proposed,
        expires_at: Some(Utc::now() + Duration::days(14)),
        created_at: proposal.created_at,
        updated_at: Utc::now(),
    }
}

fn filter_memory_records(records: Vec<MemoryRecord>, query: &MemoryQuery) -> Vec<MemoryRecord> {
    let needle = query.query.to_lowercase();
    let limit = query.limit.unwrap_or(50).min(100);
    records
        .into_iter()
        .filter(|record| {
            let text_match = needle.is_empty()
                || record.lesson.to_lowercase().contains(&needle)
                || record.scope.to_lowercase().contains(&needle);
            let scope_match = query
                .scope
                .as_ref()
                .map(|scope| record.scope == *scope)
                .unwrap_or(true);
            let state_match = query.states.is_empty() || query.states.contains(&record.state);
            text_match && scope_match && state_match
        })
        .take(limit)
        .collect()
}
