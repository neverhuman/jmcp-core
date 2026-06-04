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
mod tests {
    use super::*;
    use chrono::{Duration, Utc};
    use jmcp_domain::{
        CapabilityAuth, CapabilityTransport, EscalationRequirement, HealthLevel, SideEffectClass,
        ToolCallMode, ToolCallStatus,
    };
    use serde_json::json;
    use uuid::Uuid;

    struct CompatAdapter;

    #[async_trait]
    impl Adapter for CompatAdapter {
        fn service_card(&self) -> ServiceCard {
            ServiceCard {
                name: "compat".to_owned(),
                version: "0.1.0".to_owned(),
                subjects: vec!["*/compat/*".to_owned()],
                capabilities: vec!["work-order".to_owned()],
            }
        }

        async fn execute(&self, _work_order: &WorkOrder) -> Result<Vec<Evidence>> {
            Ok(vec![Evidence {
                kind: "compat.executed".to_owned(),
                uri: "memory://compat/evidence".to_owned(),
                captured_at: Utc::now(),
            }])
        }
    }

    struct DefaultCapabilityAdapter;

    #[async_trait]
    impl Adapter for DefaultCapabilityAdapter {
        fn service_card(&self) -> ServiceCard {
            ServiceCard {
                name: "default-capability".to_owned(),
                version: "0.1.0".to_owned(),
                subjects: vec!["*/default/*".to_owned()],
                capabilities: vec!["compat-work-order".to_owned()],
            }
        }

        async fn execute(&self, _work_order: &WorkOrder) -> Result<Vec<Evidence>> {
            Ok(Vec::new())
        }
    }

    impl CapabilityAdapter for DefaultCapabilityAdapter {}

    #[test]
    fn rejects_missing_matching_lease_before_adapter_side_effects() {
        let work_order = WorkOrder::submit("t/s/e", "demo", json!({}));
        let lease = Lease {
            work_order_id: work_order.id,
            holder: "other".to_owned(),
            expires_at: Utc::now() + Duration::minutes(5),
        };

        assert!(require_valid_lease(&work_order, &lease, "adapter").is_err());
    }

    #[test]
    fn adapter_error_display_carries_agent_context() {
        let err = AdapterError::fail_closed("jeryu");
        let rendered = err.to_string();
        // The Display must surface every recovery field so the next agent can
        // act without reading the source.
        assert!(
            rendered.contains(&err.purpose),
            "purpose missing: {rendered}"
        );
        assert!(rendered.contains(&err.reason), "reason missing: {rendered}");
        assert!(
            rendered.contains(&err.repair_hint),
            "repair_hint missing: {rendered}"
        );
        assert!(
            rendered.contains(err.docs_url),
            "docs_url missing: {rendered}"
        );
        for fix in &err.common_fixes {
            assert!(
                rendered.contains(fix),
                "common_fix `{fix}` missing: {rendered}"
            );
        }
        assert!(rendered.contains("jeryu"));
    }

    #[test]
    fn fail_closed_preserves_typed_error_through_anyhow() {
        let err = fail_closed("jekko");
        // The agent-friendly typed error survives the `.into()` into anyhow.
        let typed = err
            .downcast_ref::<AdapterError>()
            .expect("fail_closed yields a typed AdapterError");
        assert!(typed.purpose.contains("jekko"));
        assert!(!typed.common_fixes.is_empty());
        assert!(typed.repair_hint.contains("re-run"));
        // And the rendered anyhow chain still shows the recovery context.
        let rendered = err.to_string();
        assert!(rendered.contains("docs_url="));
        assert!(rendered.contains("repair_hint="));
    }

    #[tokio::test]
    async fn compat_adapter_still_compiles_with_original_contract() {
        fn accepts_compat_adapter<T: Adapter>(_adapter: &T) {}

        let adapter = CompatAdapter;
        accepts_compat_adapter(&adapter);
        let work_order = WorkOrder::submit("t/compat/e", "compat.execute", json!({}));
        let evidence = adapter.execute(&work_order).await.unwrap();
        assert_eq!(evidence[0].kind, "compat.executed");
    }

    #[tokio::test]
    async fn unsupported_capability_execution_returns_agent_readable_diagnostics() {
        let adapter = DefaultCapabilityAdapter;
        let call = sample_capability_call();

        let err = adapter
            .dry_run_capability(call.clone())
            .await
            .expect_err("default dry-run must fail closed");
        assert_capability_diagnostic(&err, "dry_run_capability", "jmcp.test.read");

        let err = adapter
            .invoke_capability(call.clone())
            .await
            .expect_err("default invoke must fail closed");
        assert_capability_diagnostic(&err, "invoke_capability", "jmcp.test.read");

        let err = adapter
            .stream_capability(call.clone())
            .await
            .expect_err("default stream must fail closed");
        assert_capability_diagnostic(&err, "stream_capability", "jmcp.test.read");

        let err = adapter
            .cancel_capability(CapabilityCancelCall {
                capability_id: call.capability.id.clone(),
                plan: call.plan,
                lease: call.lease,
                risk_tier: call.risk_tier,
            })
            .await
            .expect_err("default cancel must fail closed");
        assert_capability_diagnostic(&err, "cancel_capability", "jmcp.test.read");
    }

    #[tokio::test]
    async fn unsupported_capability_discovery_is_typed_and_actionable() {
        let adapter = DefaultCapabilityAdapter;
        let err = adapter
            .capabilities()
            .await
            .expect_err("default discovery must fail closed");
        assert_capability_diagnostic(&err, "capabilities", "<none>");
    }

    fn assert_capability_diagnostic(err: &anyhow::Error, operation: &str, capability_id: &str) {
        let typed = err
            .downcast_ref::<AdapterError>()
            .expect("unsupported capability yields typed AdapterError");
        assert!(typed.purpose.contains(operation));
        assert!(typed.reason.contains("failing closed"));
        assert!(typed.reason.contains(capability_id));
        assert!(typed.repair_hint.contains(capability_id));
        assert!(!typed.common_fixes.is_empty());

        let rendered = err.to_string();
        assert!(rendered.contains("docs_url="));
        assert!(rendered.contains("repair_hint="));
        assert!(rendered.contains(operation));
        assert!(rendered.contains(capability_id));
    }

    fn sample_capability_call() -> CapabilityExecutionCall {
        let created_at = Utc::now();
        let capability = CapabilityCard {
            id: "jmcp.test.read".to_owned(),
            name: "JMCP Test Read".to_owned(),
            owner: "adapter-sdk".to_owned(),
            provider: "default-capability".to_owned(),
            description: "Read-only test capability".to_owned(),
            transport: CapabilityTransport::Internal,
            risk_tier: RiskTier::R0,
            schema: json!({"type": "object"}),
            cost: "local read budget".to_owned(),
            latency: "instant".to_owned(),
            health: HealthLevel::Nominal,
            auth: CapabilityAuth::None,
            side_effects: SideEffectClass::ReadOnly,
            escalation: EscalationRequirement::for_risk(RiskTier::R0),
            examples: Vec::new(),
            source: "test".to_owned(),
            updated_at: created_at,
        };
        let plan = ToolCallPlan {
            id: Uuid::new_v4(),
            capability_id: capability.id.clone(),
            mode: ToolCallMode::DryRun,
            input: json!({"query": "status"}),
            risk_tier: RiskTier::R0,
            requires_approval: false,
            lease_required: false,
            replay_safe: true,
            idempotency_key: None,
            plan_id: None,
            plan_node_id: None,
            status: ToolCallStatus::Planned,
            created_at,
        };
        CapabilityExecutionCall {
            capability,
            plan,
            lease: None,
            risk_tier: RiskTier::R0,
        }
    }
}
