use jcp_core::{Envelope, LocalSigner};
use jmcp_domain::{
    Approval, ApprovalChallenge, AttentionPacket, Evidence, IncidentRecord, Lease, MemoryRecord,
    ReplayCheckpoint, WorkOrder,
};
use jmcp_store::StoredEvent;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{AppResult, AppState};

impl AppState {
    pub fn submit_envelope(&self, envelope: Envelope) -> AppResult<WorkOrder> {
        envelope.validate()?;
        let signer = LocalSigner::load_or_create_default()?;
        envelope.verify_local_signature(&signer)?;
        let mut work_order = WorkOrder::submit(envelope.subject, envelope.kind, envelope.payload);
        work_order
            .attention
            .extend(self.policy.evaluate(&work_order));
        self.store
            .lock()
            .expect("store lock")
            .append_work_order("work_order.submitted", &work_order)?;
        Ok(work_order)
    }

    pub fn list_work_orders(&self) -> AppResult<Vec<WorkOrder>> {
        Ok(self.store.lock().expect("store lock").list_work_orders()?)
    }

    pub fn work_order(&self, id: Uuid) -> AppResult<Option<WorkOrder>> {
        Ok(self.store.lock().expect("store lock").get_work_order(id)?)
    }

    pub fn list_leases(&self) -> AppResult<Vec<Lease>> {
        Ok(self.store.lock().expect("store lock").list_leases()?)
    }

    pub fn list_approvals(&self) -> AppResult<Vec<Approval>> {
        Ok(self.store.lock().expect("store lock").list_approvals()?)
    }

    pub fn list_approval_challenges(&self) -> AppResult<Vec<ApprovalChallenge>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_approval_challenges()?)
    }

    pub fn list_evidence(&self) -> AppResult<Vec<Evidence>> {
        Ok(self.store.lock().expect("store lock").list_evidence()?)
    }

    pub fn attention_packets(&self) -> AppResult<Vec<AttentionPacket>> {
        self.attention_inbox()
    }

    pub fn list_effects(&self) -> AppResult<Value> {
        Ok(json!(self
            .store
            .lock()
            .expect("store lock")
            .list_effects()?))
    }

    pub fn replay_summary(&self) -> AppResult<Value> {
        let store = self.store.lock().expect("store lock");
        Ok(json!({
            "events": store.event_count()?,
            "checkpoints": store.list_replay_checkpoints()?,
            "replayed_work_orders": store.replay_work_orders()?.len(),
            "side_effects_reissued": false,
        }))
    }

    pub fn replay_from_events(&self) -> AppResult<ReplayCheckpoint> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .rebuild_work_order_projection_from_events()?)
    }

    pub fn event_watermark(&self) -> AppResult<i64> {
        Ok(self.store.lock().expect("store lock").event_watermark()?)
    }

    pub fn events_after(&self, after: i64) -> AppResult<Vec<StoredEvent>> {
        Ok(self.store.lock().expect("store lock").events_after(after)?)
    }

    pub fn incidents(&self) -> AppResult<Vec<IncidentRecord>> {
        self.incident_records()
    }

    pub fn memory_proposals(&self) -> AppResult<Vec<MemoryRecord>> {
        self.memory_records()
    }
}
