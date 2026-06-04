use anyhow::Result;
use async_trait::async_trait;
use jmcp_domain::{
    CapabilityCard, Evidence, Lease, RiskTier, ServiceCard, ToolCallPlan, ToolObservation,
    WorkOrder,
};

#[async_trait]
pub trait Adapter: Send + Sync {
    fn service_card(&self) -> ServiceCard;
    async fn execute(&self, work_order: &WorkOrder) -> Result<Vec<Evidence>>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityExecutionCall {
    pub capability: CapabilityCard,
    pub plan: ToolCallPlan,
    pub lease: Option<Lease>,
    pub risk_tier: RiskTier,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityCancelCall {
    pub capability_id: String,
    pub plan: ToolCallPlan,
    pub lease: Option<Lease>,
    pub risk_tier: RiskTier,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityExecutionOutcome {
    pub observation: ToolObservation,
    pub evidence: Vec<Evidence>,
    pub risk_tier: RiskTier,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityStreamFrame {
    pub sequence: u64,
    pub observation: ToolObservation,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapabilityStream {
    pub frames: Vec<CapabilityStreamFrame>,
}

#[async_trait]
pub trait CapabilityAdapter: Adapter {
    async fn capabilities(&self) -> Result<Vec<CapabilityCard>> {
        Err(self.unsupported_capability_operation("capabilities", None))
    }

    async fn dry_run_capability(
        &self,
        call: CapabilityExecutionCall,
    ) -> Result<CapabilityExecutionOutcome> {
        Err(self.unsupported_capability_operation("dry_run_capability", Some(&call.capability.id)))
    }

    async fn invoke_capability(
        &self,
        call: CapabilityExecutionCall,
    ) -> Result<CapabilityExecutionOutcome> {
        Err(self.unsupported_capability_operation("invoke_capability", Some(&call.capability.id)))
    }

    async fn stream_capability(&self, call: CapabilityExecutionCall) -> Result<CapabilityStream> {
        Err(self.unsupported_capability_operation("stream_capability", Some(&call.capability.id)))
    }

    async fn cancel_capability(
        &self,
        call: CapabilityCancelCall,
    ) -> Result<CapabilityExecutionOutcome> {
        Err(self.unsupported_capability_operation("cancel_capability", Some(&call.capability_id)))
    }

    fn unsupported_capability_operation(
        &self,
        operation: &'static str,
        capability_id: Option<&str>,
    ) -> anyhow::Error {
        let service = self.service_card().name;
        AdapterError::unsupported_capability(&service, operation, capability_id).into()
    }
}

/// An AGENT-FRIENDLY typed adapter error.
///
/// Unlike a bare `anyhow::anyhow!`, this carries the explicit, machine- and
/// agent-readable context an autonomous worker needs to recover without
/// guessing: *what* was being attempted ([`purpose`](Self::purpose)), *why* it
/// failed ([`reason`](Self::reason)), a short list of [`common_fixes`] to try,
/// a [`docs_url`] for the full runbook, and a concrete [`repair_hint`] naming
/// where to rerun once the fix is applied.
///
/// It implements [`std::error::Error`] and [`std::fmt::Display`] by hand (no
/// extra dependency), and converts into [`anyhow::Error`] via `?`/`.into()` so
/// existing fail-closed call sites keep compiling unchanged.
///
/// [`common_fixes`]: Self::common_fixes
/// [`docs_url`]: Self::docs_url
/// [`repair_hint`]: Self::repair_hint
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterError {
    /// What the adapter was trying to accomplish when it failed.
    pub purpose: String,
    /// Why it failed, in human-readable terms.
    pub reason: String,
    /// Ordered list of concrete things an operator/agent can try.
    pub common_fixes: Vec<&'static str>,
    /// URL of the runbook / docs for this failure class.
    pub docs_url: &'static str,
    /// Concrete next step naming exactly where to rerun once fixed.
    pub repair_hint: String,
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // One self-contained, agent-parseable line per field so the next agent
        // knows what was attempted, why it failed, how to fix it, and where to
        // rerun -- without needing the source.
        write!(
            f,
            "adapter error: purpose={}; reason={}",
            self.purpose, self.reason
        )?;
        if !self.common_fixes.is_empty() {
            write!(f, "; common_fixes=[{}]", self.common_fixes.join(", "))?;
        }
        write!(f, "; docs_url={}", self.docs_url)?;
        write!(f, "; repair_hint={}", self.repair_hint)
    }
}

impl std::error::Error for AdapterError {}

impl AdapterError {
    /// Build the fail-closed (adapter not configured) error for `service`.
    ///
    /// Centralizes the agent-friendly context so every adapter's fail-closed
    /// path produces the same recoverable shape.
    pub fn fail_closed(service: &str) -> Self {
        Self {
            purpose: format!("execute a work order via the {service} adapter"),
            reason: format!(
                "the {service} adapter is not configured for this work order; failing closed"
            ),
            common_fixes: vec![
                "confirm the work-order kind/subject is one this adapter handles",
                "set the adapter's required environment (e.g. *_BASE_URL / *_API_KEY)",
                "route the work order to the adapter that owns its subject",
            ],
            docs_url: "https://docs.jmcp.dev/adapters/fail-closed",
            repair_hint: format!(
                "fix the configuration/routing above, then re-run the work order against the {service} adapter"
            ),
        }
    }

    pub fn unsupported_capability(
        service: &str,
        operation: &str,
        capability_id: Option<&str>,
    ) -> Self {
        let capability = capability_id.unwrap_or("<none>");
        Self {
            purpose: format!("{operation} via the {service} adapter capability interface"),
            reason: format!(
                "the {service} adapter does not support {operation} for capability {capability}; failing closed"
            ),
            common_fixes: vec![
                "confirm the adapter implements CapabilityAdapter for this capability",
                "route the call to a provider that advertises the capability card",
                "use the compatibility work-order Adapter::execute path when capability execution is not available",
            ],
            docs_url: "https://docs.jmcp.dev/adapters/capabilities",
            repair_hint: format!(
                "wire {service}.{operation} to a governed capability provider, then rerun capability {capability}"
            ),
        }
    }
}

/// Construct the agent-friendly fail-closed error for `service` as an
/// [`anyhow::Error`], so existing `Err(fail_closed("..."))` call sites in the
/// adapters keep compiling unchanged.
pub fn fail_closed(service: &str) -> anyhow::Error {
    AdapterError::fail_closed(service).into()
}

pub fn require_valid_lease(work_order: &WorkOrder, lease: &Lease, holder: &str) -> Result<()> {
    lease.validate_for(work_order.id, holder)?;
    Ok(())
}

pub async fn execute_with_lease<A>(
    adapter: &A,
    work_order: &WorkOrder,
    lease: &Lease,
    holder: &str,
) -> Result<Vec<Evidence>>
where
    A: Adapter,
{
    require_valid_lease(work_order, lease, holder)?;
    adapter.execute(work_order).await
}

#[cfg(test)]
mod tests;
