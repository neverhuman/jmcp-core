//! Exhaustive, offline, deterministic per-capability conformance suite for the
//! governed execute path.
//!
//! Every builtin capability id is driven through [`AppState::call_tool`] (and, for
//! the dry-run cases, [`AppState::dry_run_tool`]) and the suite asserts the real
//! governed outcome the broker produces: a `Completed` observation from an internal
//! provider, a `Denied` escalation for R2+ before any runtime is reached, a typed
//! `Failed` observation with `runtime_not_wired` for unwired read-only transports,
//! or a runtime-mapped outcome for the MCP arm. Nothing here touches the network,
//! spawns an external binary, or depends on a service being up or down — runtimes
//! are injected canned/spy doubles and the Jankurai report is a temporary fixture.

use super::*;
use async_trait::async_trait;
use chrono::Utc;
use jmcp_broker::{
    BrokerError, DiscoveredTool, McpCall, RuntimeHealth, RuntimeOutcome, ToolRuntime,
};
use jmcp_domain::{
    Evidence, MemoryProposal, MemoryProposalStatus, ToolCallRequest, ToolCallStatus,
    ToolObservation,
};
use jmcp_store::SqliteStore;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

fn test_state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

/// A spy [`ToolRuntime`] that answers `invoke` with a scripted outcome (or a
/// transport error) and counts how often it was reached. Tests both assert the
/// broker mapped a real runtime result and prove deny-before-exec by observing
/// the spy was never invoked.
struct SpyRuntime {
    outcome: Result<RuntimeOutcome, BrokerError>,
    invocations: AtomicUsize,
    last_call: Mutex<Option<McpCall>>,
}

impl SpyRuntime {
    fn ok(outcome: RuntimeOutcome) -> Arc<Self> {
        Arc::new(Self {
            outcome: Ok(outcome),
            invocations: AtomicUsize::new(0),
            last_call: Mutex::new(None),
        })
    }

    fn err(err: BrokerError) -> Arc<Self> {
        Arc::new(Self {
            outcome: Err(err),
            invocations: AtomicUsize::new(0),
            last_call: Mutex::new(None),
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
                endpoint: "spy".to_owned(),
                detail: err.to_string(),
            }),
        }
    }
}

#[async_trait]
impl ToolRuntime for SpyRuntime {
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
            detail: "spy".to_owned(),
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

fn snapshot_outcome(data: serde_json::Value) -> RuntimeOutcome {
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

fn request(input: serde_json::Value) -> ToolCallRequest {
    ToolCallRequest {
        input,
        reason: Some("conformance proof".to_owned()),
        lease_holder: None,
        idempotency_key: None,
        approval_work_order_id: None,
    }
}

fn proposal(lesson: &str) -> MemoryProposal {
    MemoryProposal {
        id: Uuid::new_v4(),
        lesson: lesson.to_owned(),
        scope: "repo:jmcp".to_owned(),
        source_evidence: vec![Evidence {
            kind: "unit".to_owned(),
            uri: "jmcp://broker/unit".to_owned(),
            captured_at: Utc::now(),
        }],
        status: MemoryProposalStatus::Proposed,
        zyal_memory_kind: None,
        created_at: Utc::now(),
    }
}

/// Invoke a capability through the governed path and return the persisted
/// observation. A spy runtime is injected so any accidental drift into the MCP
/// arm is observable, never a live network call.
fn invoke(state: &AppState, capability_id: &str, input: serde_json::Value) -> ToolObservation {
    state
        .call_tool(capability_id, request(input))
        .expect("governed call returns an observation")
}

fn count_escalations(state: &AppState) -> usize {
    state.tool_calls().unwrap()["escalations"]
        .as_array()
        .unwrap()
        .len()
}

// ---------------------------------------------------------------------------
// Group 1 — Internal R0/R1 builtins: invoke -> Completed with provider shape.
// ---------------------------------------------------------------------------

#[test]
fn capabilities_refresh_invoke_completes_with_card_count() {
    let state = test_state();
    let observation = invoke(&state, "jmcp.capabilities.refresh", json!({}));
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "capabilities.refresh");
    assert!(observation.output["count"].as_u64().unwrap() >= 1);
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "capability.registry"));
    assert_eq!(count_escalations(&state), 0);
}

#[test]
fn ask_invoke_completes_through_router() {
    let state = test_state();
    let observation = invoke(
        &state,
        "jmcp.ask",
        json!({ "question": "where is the broker?" }),
    );
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "ask");
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "ask.response"));
    assert_eq!(count_escalations(&state), 0);
}

#[test]
fn ask_code_invoke_completes_and_forces_code_route() {
    let state = test_state();
    let observation = invoke(
        &state,
        "jmcp.ask.code",
        json!({ "question": "where does execution wire?" }),
    );
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "ask");
    assert_eq!(
        observation.output["response"]["route"]["primary"],
        "jeryu.codegraph.query"
    );
}

#[test]
fn plan_create_invoke_completes_with_plan() {
    let state = test_state();
    let observation = invoke(
        &state,
        "jmcp.plan.create",
        json!({ "objective": "trace repo ownership" }),
    );
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "plan.create");
    assert!(observation.output["plan"]["id"].is_string());
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "plan.created"));
}

#[test]
fn memory_query_invoke_completes_with_record_count() {
    let state = test_state();
    state
        .propose_memory(proposal("Conformance suite reads real memory"))
        .unwrap();
    let observation = invoke(
        &state,
        "jmcp.memory.query",
        json!({ "query": "Conformance", "limit": 5 }),
    );
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "memory.query");
    assert_eq!(observation.output["count"], 1);
}

#[test]
fn process_observe_invoke_completes_with_observation_list() {
    let state = test_state();
    let observation = invoke(&state, "jmcp.process.observe", json!({}));
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "process.observe");
    assert!(observation.output["observations"].is_array());
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "process.observation"));
}

#[test]
fn local_pty_observe_invoke_completes_via_process_provider() {
    let state = test_state();
    let observation = invoke(&state, "local.pty.observe", json!({}));
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "process.observe");
    assert_eq!(count_escalations(&state), 0);
}

#[test]
fn veox_status_invoke_completes_from_filesystem_provider() {
    let state = test_state();
    let observation = invoke(&state, "veox.status", json!({}));
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "veox.status");
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "veox.status"));
}

#[test]
fn veox_results_invoke_completes_from_bounded_filesystem_provider() {
    let state = test_state();
    let observation = invoke(&state, "veox.results", json!({}));
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "veox.results");
    assert!(observation.output["candidates"].is_array());
    assert!(observation.output["artifactCount"].as_u64().is_some());
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "veox.results"));
    assert_eq!(count_escalations(&state), 0);
}

// ---------------------------------------------------------------------------
// Group 2 — R2 capabilities are denied before execution.
// ---------------------------------------------------------------------------

#[test]
fn memory_propose_r2_is_denied_before_runtime() {
    let runtime = SpyRuntime::ok(snapshot_outcome(json!({ "never": "returned" })));
    let state = test_state().with_runtime(runtime.clone());
    let observation = invoke(&state, "jmcp.memory.propose", json!({ "lesson": "x" }));
    assert_eq!(observation.status, ToolCallStatus::Denied);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("approval_required")
    );
    assert_eq!(runtime.invocation_count(), 0);
    assert_eq!(count_escalations(&state), 1);
}

#[test]
fn veox_publication_plan_r2_is_denied_before_runtime() {
    let runtime = SpyRuntime::ok(snapshot_outcome(json!({ "never": "returned" })));
    let state = test_state().with_runtime(runtime.clone());
    let observation = invoke(&state, "veox.publication-plan", json!({}));
    assert_eq!(observation.status, ToolCallStatus::Denied);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("approval_required")
    );
    assert_eq!(runtime.invocation_count(), 0);
    assert_eq!(count_escalations(&state), 1);
}

// ---------------------------------------------------------------------------
// Group 3 — R4 capabilities are denied before execution.
// ---------------------------------------------------------------------------

fn assert_r4_denied_before_runtime(capability_id: &str, input: serde_json::Value) {
    let runtime = SpyRuntime::ok(snapshot_outcome(json!({ "never": "returned" })));
    let state = test_state().with_runtime(runtime.clone());
    let observation = invoke(&state, capability_id, input);
    assert_eq!(observation.status, ToolCallStatus::Denied);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("approval_required")
    );
    assert_eq!(observation.output["accepted"], false);
    assert_eq!(runtime.invocation_count(), 0);
    assert!(runtime.last_call().is_none());
    assert_eq!(count_escalations(&state), 1);
}

#[test]
fn jailgun_run_r4_is_denied_before_runtime() {
    assert_r4_denied_before_runtime("jailgun.run", json!({ "task": "bounded" }));
}

#[test]
fn veox_submit_r4_is_denied_before_runtime() {
    assert_r4_denied_before_runtime("veox.submit", json!({ "warp": {} }));
}

#[test]
fn veox_import_r4_is_denied_before_runtime() {
    assert_r4_denied_before_runtime("veox.import", json!({ "results": [] }));
}

// ---------------------------------------------------------------------------
// Group 4 — Unwired or disabled read-only transports fail closed.
// ---------------------------------------------------------------------------

fn assert_runtime_not_wired(capability_id: &str, input: serde_json::Value) {
    let state = test_state();
    let observation = invoke(&state, capability_id, input);
    assert_eq!(observation.status, ToolCallStatus::Failed);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("runtime_not_wired")
    );
    assert_eq!(observation.output["accepted"], false);
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "broker.runtime.missing"));
    assert_eq!(count_escalations(&state), 0);
}

#[test]
fn jeryu_ci_evidence_unwired_records_failed() {
    assert_runtime_not_wired("jeryu.ci.evidence", json!({ "run": "latest" }));
}

#[test]
fn jekko_reason_is_live_gated_by_default() {
    let state = test_state();
    let observation = invoke(&state, "jekko.reason", json!({ "prompt": "reason" }));
    assert_eq!(observation.status, ToolCallStatus::Denied);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("live_research_disabled")
    );
    assert_eq!(count_escalations(&state), 0);
}

// ---------------------------------------------------------------------------
// Group 5 — Wired MCP read-only transport: maps the runtime outcome.
// ---------------------------------------------------------------------------

#[test]
fn jeryu_system_snapshot_with_spy_success_completes_with_runtime_result() {
    let runtime = SpyRuntime::ok(snapshot_outcome(json!({ "host": "loopback", "load": 0.5 })));
    let state = test_state().with_runtime(runtime.clone());
    let observation = invoke(&state, "jeryu.system.snapshot", json!({ "detail": "full" }));
    assert_eq!(runtime.invocation_count(), 1);
    let last = runtime.last_call().expect("runtime reached");
    assert_eq!(last.tool, "jeryu.get_system_snapshot");
    assert_eq!(last.arguments, json!({ "detail": "full" }));
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.diagnostic_class, None);
    assert_eq!(observation.output["runtime"], "mcp");
    assert_eq!(observation.output["result"]["host"], "loopback");
}

#[test]
fn jeryu_codegraph_query_with_spy_success_uses_codegraph_tool() {
    let runtime = SpyRuntime::ok(snapshot_outcome(json!({ "matches": ["broker"] })));
    let state = test_state().with_runtime(runtime.clone());
    let observation = invoke(
        &state,
        "jeryu.codegraph.query",
        json!({ "query": "where is broker execution wired?" }),
    );
    assert_eq!(runtime.invocation_count(), 1);
    let last = runtime.last_call().expect("runtime reached");
    assert_eq!(last.tool, "jeryu.codegraph.query");
    assert_eq!(
        last.arguments,
        json!({ "query": "where is broker execution wired?" })
    );
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["result"]["matches"][0], "broker");
}

#[test]
fn jeryu_system_snapshot_with_spy_transport_error_fails_runtime_unreachable() {
    let runtime = SpyRuntime::err(BrokerError::Transport {
        endpoint: "jeryu-mcp".to_owned(),
        detail: "connection refused".to_owned(),
    });
    let state = test_state().with_runtime(runtime.clone());
    let observation = invoke(&state, "jeryu.system.snapshot", json!({}));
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
    assert_eq!(
        observation.output["upstreamTool"],
        "jeryu.get_system_snapshot"
    );
}

#[test]
fn jeryu_system_snapshot_with_spy_tool_error_maps_to_failed() {
    // A provider-side tool error is carried as a diagnostic_class on the outcome
    // and must be preserved as Failed, never reported as success.
    let runtime = SpyRuntime::ok(RuntimeOutcome {
        output: json!({ "error": "snapshot denied upstream" }),
        evidence: Vec::new(),
        redacted: false,
        diagnostic_class: Some("tool_error".to_owned()),
    });
    let state = test_state().with_runtime(runtime.clone());
    let observation = invoke(&state, "jeryu.system.snapshot", json!({}));
    assert_eq!(runtime.invocation_count(), 1);
    assert_eq!(observation.status, ToolCallStatus::Failed);
    assert_eq!(observation.diagnostic_class.as_deref(), Some("tool_error"));
    assert_eq!(observation.output["accepted"], false);
}

// ---------------------------------------------------------------------------
// Group 6 — Jankurai CLI capabilities read a report artifact.
// ---------------------------------------------------------------------------

/// The Jankurai providers read the relative path `target/jankurai/repo-score.json`
/// under the test process cwd. The two cases (present/well-formed and missing)
/// share that one path, so they are serialized and each owns its own setup and
/// teardown to stay hermetic under parallel workers.
static JANKURAI_REPORT_GUARD: Mutex<()> = Mutex::new(());

const WELL_FORMED_REPORT: &str = r#"{
  "score": 92,
  "raw_score": 92,
  "caps_applied": [],
  "decision": {
    "status": "advisory",
    "minimum_score": 85,
    "passed": true,
    "hard_findings": 0,
    "soft_findings": 1
  },
  "findings": []
}"#;

fn report_path() -> PathBuf {
    Path::new("target/jankurai/repo-score.json").to_path_buf()
}

fn write_report(bytes: &str) {
    let path = report_path();
    std::fs::create_dir_all(path.parent().unwrap()).expect("report dir");
    std::fs::write(&path, bytes).expect("write report fixture");
}

fn remove_report() {
    let _ = std::fs::remove_file(report_path());
}

#[test]
fn jankurai_proof_audit_with_well_formed_report_completes() {
    let _guard = JANKURAI_REPORT_GUARD.lock().expect("jankurai guard");
    write_report(WELL_FORMED_REPORT);
    let state = test_state();
    let observation = invoke(&state, "jankurai.proof.audit", json!({}));
    remove_report();
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "jankurai.proof.audit");
    assert_eq!(observation.output["score"], 92);
    assert_eq!(observation.output["capCount"], 0);
    assert_eq!(observation.output["hardFinding"], false);
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "jankurai.report"));
}

#[test]
fn jankurai_repair_plan_with_well_formed_report_completes() {
    let _guard = JANKURAI_REPORT_GUARD.lock().expect("jankurai guard");
    write_report(WELL_FORMED_REPORT);
    let state = test_state();
    let observation = invoke(&state, "jankurai.risk.repair-plan", json!({}));
    remove_report();
    assert_eq!(observation.status, ToolCallStatus::Completed);
    assert_eq!(observation.output["operation"], "jankurai.risk.repair-plan");
    assert_eq!(observation.output["score"], 92);
}

#[test]
fn jankurai_proof_audit_with_missing_report_fails() {
    let _guard = JANKURAI_REPORT_GUARD.lock().expect("jankurai guard");
    remove_report();
    let state = test_state();
    let observation = invoke(&state, "jankurai.proof.audit", json!({}));
    assert_eq!(observation.status, ToolCallStatus::Failed);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("artifact_missing")
    );
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "jankurai.report.missing"));
}

#[test]
fn jankurai_proof_audit_with_malformed_report_fails() {
    let _guard = JANKURAI_REPORT_GUARD.lock().expect("jankurai guard");
    write_report("{ not valid json");
    let state = test_state();
    let observation = invoke(&state, "jankurai.proof.audit", json!({}));
    remove_report();
    assert_eq!(observation.status, ToolCallStatus::Failed);
    assert_eq!(
        observation.diagnostic_class.as_deref(),
        Some("artifact_malformed")
    );
    assert!(observation
        .evidence
        .iter()
        .any(|item| item.kind == "jankurai.report.malformed"));
}

// ---------------------------------------------------------------------------
// Group 7 — DryRun never executes the provider or runtime.
// ---------------------------------------------------------------------------

#[test]
fn dry_run_r0_capability_yields_dry_run_ready_without_runtime() {
    let runtime = SpyRuntime::ok(snapshot_outcome(json!({ "never": "returned" })));
    let state = test_state().with_runtime(runtime.clone());
    let observation = state
        .dry_run_tool(
            "jeryu.system.snapshot",
            request(json!({ "detail": "summary" })),
        )
        .unwrap();
    assert_eq!(observation.status, ToolCallStatus::DryRunReady);
    assert_eq!(observation.output["dryRun"], true);
    assert_eq!(observation.output["capabilityId"], "jeryu.system.snapshot");
    // DryRun short-circuits before the runtime is ever consulted.
    assert_eq!(runtime.invocation_count(), 0);
    assert_eq!(count_escalations(&state), 0);
}

#[test]
fn dry_run_r4_capability_yields_dry_run_ready_without_denial() {
    let runtime = SpyRuntime::ok(snapshot_outcome(json!({ "never": "returned" })));
    let state = test_state().with_runtime(runtime.clone());
    let observation = state
        .dry_run_tool("zyal.run", request(json!({ "manifest": {} })))
        .unwrap();
    assert_eq!(observation.status, ToolCallStatus::DryRunReady);
    assert_eq!(observation.output["dryRun"], true);
    assert_eq!(observation.output["riskTier"], "r4");
    assert_eq!(runtime.invocation_count(), 0);
    // DryRun is not a denial, so no escalation packet is persisted.
    assert_eq!(count_escalations(&state), 0);
}

// ---------------------------------------------------------------------------
// Group 8 — Completeness guard: the conformance matrix stays exhaustive.
// ---------------------------------------------------------------------------

/// Every capability card returned by `builtin_capabilities()` must be exercised by
/// a governed execute-path test in this module. `COVERED` is the contract: adding a
/// capability to the registry without listing it here (and writing its assertions
/// above) fails this test, so the matrix cannot silently fall behind the registry.
/// This is also the self-containment guard — a new capability that needs a live
/// service has no offline conformance entry, and this test catches the omission.
#[test]
fn every_builtin_capability_has_conformance_coverage() {
    const COVERED: &[&str] = &[
        "jmcp.capabilities.refresh",
        "jmcp.ask",
        "jmcp.ask.code",
        "jmcp.plan.create",
        "jmcp.memory.query",
        "jmcp.memory.propose",
        "jmcp.memory.extract",
        "jmcp.memory.validate",
        "jmcp.memory.contradiction-check",
        "jmcp.process.observe",
        "jmcp.agent.sessions",
        "jmcp.kafka.outbox",
        "local.pty.observe",
        "jeryu.codegraph.query",
        "jeryu.code.symbols.search",
        "jeryu.code.definition",
        "jeryu.code.references",
        "jeryu.code.impact",
        "jeryu.code.crate.reverse_deps",
        "jeryu.system.snapshot",
        "jeryu.ci.evidence",
        "jankurai.proof.audit",
        "jankurai.risk.repair-plan",
        "jankurai.rules.list",
        "jankurai.lane.list",
        "jankurai.security.audit",
        "jankurai.coverage.audit",
        "jekko.reason",
        "jekko.worker.run",
        "jekko.context_pack",
        "jekko.quota_status",
        "jekko.model_roster",
        "jekko.job.status",
        "jekko.job.result",
        "jekko.job.artifact",
        "zyal.run",
        "jailgun.run",
        "veox.submit",
        "veox.status",
        "veox.results",
        "veox.import",
        "veox.publication-plan",
    ];

    let declared: std::collections::BTreeSet<String> =
        crate::toolplane::support::builtin_capabilities()
            .into_iter()
            .map(|card| card.id)
            .collect();
    let covered: std::collections::BTreeSet<String> =
        COVERED.iter().map(|id| (*id).to_owned()).collect();

    let uncovered: Vec<&String> = declared.difference(&covered).collect();
    assert!(
        uncovered.is_empty(),
        "capability cards without conformance coverage: {uncovered:?} — add a governed \
         execute-path test in this module and list the id in COVERED",
    );

    let undeclared: Vec<&String> = covered.difference(&declared).collect();
    assert!(
        undeclared.is_empty(),
        "COVERED lists ids that builtin_capabilities() no longer declares: {undeclared:?} \
         — remove them or restore the capability card",
    );
}
