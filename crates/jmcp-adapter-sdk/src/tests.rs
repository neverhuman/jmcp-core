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
    // The Display must surface every recovery field so the next agent can act
    // without reading the source.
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
