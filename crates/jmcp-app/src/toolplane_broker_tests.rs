use super::*;
use async_trait::async_trait;
use chrono::Utc;
use jmcp_broker::{
    BrokerError, DiscoveredTool, McpCall, RuntimeHealth, RuntimeOutcome, ToolRuntime,
};
use jmcp_domain::{
    Evidence, MemoryProposal, MemoryProposalStatus, PlanRequest, PlanStatus, PlanStepStatus,
    ToolCallRequest, ToolCallStatus,
};
use jmcp_store::SqliteStore;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use uuid::Uuid;

fn test_state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

/// A canned [`ToolRuntime`] that answers `invoke` with a scripted outcome (or a
/// transport error) and counts how many times it was invoked, so a test can both
/// assert the broker mapped a real runtime result and prove deny-before-exec by
/// observing the runtime was never reached.
struct CannedRuntime {
    outcome: Result<RuntimeOutcome, BrokerError>,
    invocations: AtomicUsize,
    last_call: std::sync::Mutex<Option<McpCall>>,
}

impl CannedRuntime {
    fn ok(outcome: RuntimeOutcome) -> Arc<Self> {
        Arc::new(Self {
            outcome: Ok(outcome),
            invocations: AtomicUsize::new(0),
            last_call: std::sync::Mutex::new(None),
        })
    }

    fn err(err: BrokerError) -> Arc<Self> {
        Arc::new(Self {
            outcome: Err(err),
            invocations: AtomicUsize::new(0),
            last_call: std::sync::Mutex::new(None),
        })
    }

    fn invocation_count(&self) -> usize {
        self.invocations.load(Ordering::SeqCst)
    }

    fn last_call(&self) -> Option<McpCall> {
        self.last_call.lock().expect("last_call lock").clone()
    }

    fn clone_outcome(&self) -> Result<RuntimeOutcome, BrokerError> {
        match &self.outcome {
            Ok(outcome) => Ok(outcome.clone()),
            Err(err) => Err(BrokerError::Transport {
                endpoint: "canned".to_owned(),
                detail: err.to_string(),
            }),
        }
    }
}

#[async_trait]
impl ToolRuntime for CannedRuntime {
    fn kind(&self) -> &str {
        "mcp"
    }

    async fn discover(&self) -> jmcp_broker::Result<Vec<DiscoveredTool>> {
        Ok(Vec::new())
    }

    async fn health(&self) -> jmcp_broker::Result<RuntimeHealth> {
        Ok(RuntimeHealth {
            reachable: true,
            kind: "mcp".to_owned(),
            detail: "canned".to_owned(),
        })
    }

    async fn dry_run(&self, call: McpCall) -> jmcp_broker::Result<RuntimeOutcome> {
        self.invoke(call).await
    }

    async fn invoke(&self, call: McpCall) -> jmcp_broker::Result<RuntimeOutcome> {
        self.invocations.fetch_add(1, Ordering::SeqCst);
        *self.last_call.lock().expect("last_call lock") = Some(call);
        self.clone_outcome()
    }
}

fn runtime_outcome(data: serde_json::Value) -> RuntimeOutcome {
    RuntimeOutcome {
        output: data,
        evidence: vec![Evidence {
            kind: "mcp.tools_call".to_owned(),
            uri: "mcp://jeryu-mcp/jeryu.get_system_snapshot".to_owned(),
            captured_at: Utc::now(),
        }],
        redacted: false,
        diagnostic_class: None,
    }
}

fn source_evidence() -> Vec<Evidence> {
    vec![Evidence {
        kind: "unit".to_owned(),
        uri: "jmcp://broker/unit".to_owned(),
        captured_at: Utc::now(),
    }]
}

fn proposal(lesson: &str) -> MemoryProposal {
    MemoryProposal {
        id: Uuid::new_v4(),
        lesson: lesson.to_owned(),
        scope: "repo:jmcp".to_owned(),
        source_evidence: source_evidence(),
        status: MemoryProposalStatus::Proposed,
        zyal_memory_kind: None,
        created_at: Utc::now(),
    }
}

#[test]
fn memory_query_invoke_returns_real_records_and_persists_observation() {
    let state = test_state();
    state
        .propose_memory(proposal("Broker tests query real memory records"))
        .unwrap();

    let observation = state
        .call_tool(
            "jmcp.memory.query",
            ToolCallRequest {
                input: json!({ "query": "Broker tests", "limit": 5 }),
                reason: Some("unit proof".to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap();

    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "memory.query");
    assert_eq!(observation.output["count"], 1);
    assert_eq!(observation.output["requestReason"], "unit proof");
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "memory.query"));
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["plans"].as_array().unwrap().len(), 1);
    assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
    assert!(calls["escalations"].as_array().unwrap().is_empty());
}

#[test]
fn jeryu_codegraph_runtime_records_completed_observation() {
    let runtime = CannedRuntime::ok(runtime_outcome(json!({ "matches": ["toolplane"] })));
    let state = test_state().with_runtime(runtime.clone());

    let observation = state
        .call_tool(
            "jeryu.codegraph.query",
            ToolCallRequest {
                input: json!({ "question": "Where is broker execution wired?" }),
                reason: None,
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap();

    assert_eq!(runtime.invocation_count(), 1);
    assert_eq!(
        runtime.last_call().expect("runtime reached").tool,
        "jeryu.codegraph.query"
    );
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["result"]["matches"][0], "toolplane");
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "mcp.tools_call"));
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
    assert!(calls["escalations"].as_array().unwrap().is_empty());
}

#[test]
fn high_risk_capability_is_denied_before_provider_execution() {
    let state = test_state();

    let observation = state
        .call_tool(
            "zyal.run",
            ToolCallRequest {
                input: json!({ "manifest": {} }),
                reason: Some("must be gated".to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap();

    assert_eq!(observation.status, ToolCallStatus::Denied);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("approval_required")
    );
    assert_eq!(observation.output["accepted"], false);
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["escalations"].as_array().unwrap().len(), 1);
}

#[test]
fn plan_execution_fails_at_unreachable_codegraph_runtime() {
    let runtime = CannedRuntime::err(BrokerError::Transport {
        endpoint: "jeryu-mcp".to_owned(),
        detail: "connection refused".to_owned(),
    });
    let state = test_state().with_runtime(runtime.clone());
    let plan = state
        .create_plan(PlanRequest {
            title: String::new(),
            objective: "Trace repo code ownership".to_owned(),
            steps: Vec::new(),
            risk_tier: None,
        })
        .unwrap();

    let executed = state.execute_plan(plan.id).unwrap();

    assert_eq!(executed.status, PlanStatus::Failed);
    assert_eq!(executed.nodes[0].status, PlanStepStatus::Completed);
    assert_eq!(executed.nodes[1].status, PlanStepStatus::Failed);
    assert_eq!(executed.nodes[2].status, PlanStepStatus::Ready);
    let calls = state.tool_calls().unwrap();
    let observations = calls["observations"].as_array().unwrap();
    assert_eq!(observations.len(), 2);
    assert!(observations
        .iter()
        .any(|observation| observation["diagnosticClass"] == "runtime_unreachable"));
}

#[test]
fn mcp_capability_invoke_maps_runtime_outcome_into_success_observation() {
    let runtime = CannedRuntime::ok(runtime_outcome(json!({
        "host": "loopback",
        "load": 0.12,
    })));
    let state = test_state().with_runtime(runtime.clone());

    let observation = state
        .call_tool(
            "jeryu.system.snapshot",
            ToolCallRequest {
                input: json!({ "detail": "summary" }),
                reason: Some("snapshot proof".to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap();

    // The success came from the injected runtime, not a synthetic placeholder.
    assert_eq!(runtime.invocation_count(), 1);
    let last_call = runtime.last_call().expect("runtime was invoked");
    assert_eq!(last_call.tool, "jeryu.get_system_snapshot");
    assert_eq!(last_call.arguments, json!({ "detail": "summary" }));

    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.diagnostic_class, None);
    assert_eq!(observation.output["accepted"], true);
    assert_eq!(observation.output["runtime"], "mcp");
    assert_eq!(observation.output["result"]["host"], "loopback");
    assert_eq!(observation.output["requestReason"], "snapshot proof");
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "mcp.tools_call"));

    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
    assert!(calls["escalations"].as_array().unwrap().is_empty());
}

#[test]
fn invoke_with_repeated_idempotency_key_reuses_prior_observation() {
    let runtime = CannedRuntime::ok(runtime_outcome(json!({
        "host": "loopback",
        "load": 0.12,
    })));
    let state = test_state().with_runtime(runtime.clone());

    let first = state
        .call_tool(
            "jeryu.system.snapshot",
            ToolCallRequest {
                input: json!({ "detail": "summary" }),
                reason: Some("first".to_owned()),
                lease_holder: None,
                idempotency_key: Some("snapshot-once".to_owned()),
                approval_work_order_id: None,
            },
        )
        .unwrap();
    let second = state
        .call_tool(
            "jeryu.system.snapshot",
            ToolCallRequest {
                input: json!({ "detail": "full" }),
                reason: Some("repeat".to_owned()),
                lease_holder: None,
                idempotency_key: Some("snapshot-once".to_owned()),
                approval_work_order_id: None,
            },
        )
        .unwrap();

    assert_eq!(first, second);
    assert_eq!(runtime.invocation_count(), 1);
    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["plans"].as_array().unwrap().len(), 1);
    assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
}

#[test]
fn unreachable_mcp_runtime_records_failed_observation_not_synthetic_success() {
    let runtime = CannedRuntime::err(BrokerError::Transport {
        endpoint: "jeryu-mcp".to_owned(),
        detail: "connection refused".to_owned(),
    });
    let state = test_state().with_runtime(runtime.clone());

    let observation = state
        .call_tool(
            "jeryu.system.snapshot",
            ToolCallRequest {
                input: json!({}),
                reason: None,
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap();

    assert_eq!(runtime.invocation_count(), 1);
    assert_eq!(observation.status, ToolCallStatus::Failed);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("runtime_unreachable")
    );
    assert_ne!(
        observation.diagnostic_class.as_deref(),
        Some("runtime_not_wired")
    );
    assert_eq!(observation.output["accepted"], false);
    assert_eq!(
        observation.output["upstreamTool"],
        "jeryu.get_system_snapshot"
    );
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "broker.runtime.unreachable"));

    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["observations"].as_array().unwrap().len(), 1);
}

#[test]
fn high_risk_mcp_capability_is_denied_before_runtime_is_reached() {
    // A runtime that would loudly fail the test if it were ever called: the
    // R4 deny gate must short-circuit before any runtime execution.
    let runtime = CannedRuntime::ok(runtime_outcome(json!({ "should": "never be returned" })));
    let state = test_state().with_runtime(runtime.clone());

    let observation = state
        .call_tool(
            "zyal.run",
            ToolCallRequest {
                input: json!({ "manifest": {} }),
                reason: Some("must be gated before exec".to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap();

    assert_eq!(observation.status, ToolCallStatus::Denied);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("approval_required")
    );
    // Deny-before-exec: the runtime was never invoked.
    assert_eq!(runtime.invocation_count(), 0);
    assert!(runtime.last_call().is_none());

    let calls = state.tool_calls().unwrap();
    assert_eq!(calls["escalations"].as_array().unwrap().len(), 1);
}
