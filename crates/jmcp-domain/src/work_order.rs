use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use uuid::Uuid;

use super::{
    Approval, ApprovalDecision, Attention, AttentionLevel, DomainError, Evidence, Lease, Task,
    WorkOrder, WorkOrderStatus,
};

impl WorkOrder {
    pub fn submit(subject: impl Into<String>, kind: impl Into<String>, payload: Value) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            subject: subject.into(),
            task: Task {
                kind: kind.into(),
                payload,
            },
            status: WorkOrderStatus::Submitted,
            evidence: Vec::new(),
            attention: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn lease(
        &mut self,
        holder: impl Into<String>,
        ttl: Duration,
    ) -> Result<Lease, DomainError> {
        self.transition(
            WorkOrderStatus::Leased,
            "lease",
            &[WorkOrderStatus::Submitted],
        )?;
        Ok(Lease {
            work_order_id: self.id,
            holder: holder.into(),
            expires_at: Utc::now() + ttl,
        })
    }

    pub fn require_approval(
        &mut self,
        approver: impl Into<String>,
        ttl: Duration,
    ) -> Result<Approval, DomainError> {
        self.transition(
            WorkOrderStatus::AwaitingApproval,
            "require_approval",
            &[WorkOrderStatus::Submitted, WorkOrderStatus::Leased],
        )?;
        Ok(Approval {
            work_order_id: self.id,
            approver: approver.into(),
            expires_at: Utc::now() + ttl,
            decision: None,
        })
    }

    pub fn apply_approval(
        &mut self,
        approval: &mut Approval,
        approver: &str,
        decision: ApprovalDecision,
    ) -> Result<(), DomainError> {
        if approval.work_order_id != self.id {
            return Err(DomainError::lease_wrong_work_order());
        }
        if approval.expires_at < Utc::now() {
            return Err(DomainError::approval_expired());
        }
        if approval.approver != approver {
            return Err(DomainError::wrong_approver());
        }
        approval.decision = Some(decision);
        match decision {
            ApprovalDecision::Approved => self.transition(
                WorkOrderStatus::Approved,
                "approve",
                &[WorkOrderStatus::AwaitingApproval],
            ),
            ApprovalDecision::Rejected => self.transition(
                WorkOrderStatus::Failed,
                "reject",
                &[WorkOrderStatus::AwaitingApproval],
            ),
        }
    }

    pub fn complete(&mut self) -> Result<(), DomainError> {
        self.transition(
            WorkOrderStatus::Completed,
            "complete",
            &[WorkOrderStatus::Leased, WorkOrderStatus::Approved],
        )
    }

    pub fn requeue_after_expired_lease(
        &mut self,
        lease: &Lease,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        if lease.work_order_id != self.id {
            return Err(DomainError::lease_wrong_work_order());
        }
        if self.status != WorkOrderStatus::Leased {
            return Err(DomainError::invalid_transition(self.status, "requeue"));
        }
        if lease.expires_at >= now {
            return Err(DomainError::invalid_transition(
                self.status,
                "requeue_unexpired_lease",
            ));
        }
        self.status = WorkOrderStatus::Submitted;
        self.updated_at = now;
        Ok(())
    }

    pub fn fail(&mut self, reason: impl Into<String>) {
        self.status = WorkOrderStatus::Failed;
        self.updated_at = Utc::now();
        self.attention.push(Attention {
            level: AttentionLevel::Warn,
            reason: reason.into(),
        });
    }

    pub fn add_evidence(&mut self, kind: impl Into<String>, uri: impl Into<String>) {
        self.evidence.push(Evidence {
            kind: kind.into(),
            uri: uri.into(),
            captured_at: Utc::now(),
        });
        self.updated_at = Utc::now();
    }

    fn transition(
        &mut self,
        to: WorkOrderStatus,
        action: &'static str,
        allowed: &[WorkOrderStatus],
    ) -> Result<(), DomainError> {
        if !allowed.contains(&self.status) {
            return Err(DomainError::invalid_transition(self.status, action));
        }
        self.status = to;
        self.updated_at = Utc::now();
        Ok(())
    }
}
