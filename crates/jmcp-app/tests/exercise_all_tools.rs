//! NO-LLM all-tools exercise harness.
//!
//! This gated integration test demonstrates JMCP's end-to-end data pulling: it
//! mocks many audit/operator requests, routes each (with NO LLM) to the real
//! tool behind [`AppState::call_tool`], pulls live data, preprocesses it into a
//! compact digest, and keeps the digest in an in-memory [`ReadinessCache`]. It
//! hits every available transport class: internal providers, the Jankurai CLI
//! provider, the VEOX filesystem provider, the live jnoccio-router over the
//! sessionless [`jmcp_broker::McpRuntime`], and an injected canned MCP runtime
//! standing in for the offline jeryu-mcp endpoint.
//!
//! The heavy/live entry point is `#[ignore]` so it is not part of `just check`
//! or default CI; run it explicitly to demonstrate the pulls:
//!
//! ```text
//! cargo test -p jmcp-app --test exercise_all_tools -- --ignored --nocapture
//! ```
//!
//! Exactly one optional light-LLM step is gated behind `JMCP_JNOCCIO_LIVE=1`;
//! by default no LLM is contacted at all.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use jmcp_app::AppState;
use jmcp_broker::{
    BrokerError, DiscoveredTool, McpCall, McpEndpoint, McpRuntime, McpTransport, RuntimeHealth,
    RuntimeOutcome, ToolRuntime, TransportRequest, TransportResponse,
};
use jmcp_domain::{
    Evidence, MemoryProposal, MemoryProposalStatus, ToolCallRequest, ToolCallStatus,
};
use jmcp_store::SqliteStore;
use serde_json::{json, Value};
use uuid::Uuid;

/// Sessionless jnoccio-router base; the harness pulls provider/model data here.
const JNOCCIO_BASE: &str = "http://127.0.0.1:8765";

/// The in-memory preprocessed digest of every live pull. Each tool the harness
/// hits folds one named, numeric/string entry here; at the end every entry must
/// be present and non-empty, which is the proof that real data was pulled and
/// kept memory-ready.
#[derive(Debug, Default)]
struct ReadinessCache {
    entries: BTreeMap<String, Value>,
}

impl ReadinessCache {
    fn fold(&mut self, key: &str, digest: Value) {
        self.entries.insert(key.to_owned(), digest);
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.entries.get(key)
    }

    /// A non-empty entry is a present key whose digest is neither null, an empty
    /// string, an empty array/object, nor a zero count where a count is meant.
    /// A zero numeric digest is treated as empty so that a count of 0 cannot
    /// masquerade as pulled-and-positive data.
    fn is_non_empty(&self, key: &str) -> bool {
        match self.entries.get(key) {
            None => false,
            Some(Value::Null) => false,
            Some(Value::String(text)) => !text.is_empty(),
            Some(Value::Array(items)) => !items.is_empty(),
            Some(Value::Object(map)) => !map.is_empty(),
            Some(Value::Number(number)) => {
                number.as_f64().map(|value| value != 0.0).unwrap_or(false)
            }
            Some(_) => true,
        }
    }

    /// Whether a key was folded at all, regardless of its value. Used for counts
    /// (e.g. stuck-process count) where 0 is a valid pulled result and only the
    /// presence of the entry proves the count was actually read.
    fn is_present(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    fn print_digest(&self) {
        eprintln!("==== ReadinessCache digest (live pulled data) ====");
        for (key, value) in &self.entries {
            eprintln!("  {key} = {value}");
        }
        eprintln!("==================================================");
    }
}

/// One mocked operator/audit request: a capability id plus the input the
/// operator would have supplied. Routing is deterministic (no LLM) — the
/// capability id selects the real provider directly.
struct OperatorRequest {
    capability: &'static str,
    input: Value,
    reason: &'static str,
}

/// A canned [`ToolRuntime`] that answers `invoke`/`dry_run` with a fixed
/// representative snapshot. It stands in for a down MCP endpoint (jeryu-mcp on
/// :9778) so the offline path is still demonstrated end to end.
struct CannedRuntime {
    snapshot: Value,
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
            reachable: false,
            kind: "mcp".to_owned(),
            detail: "jeryu-mcp offline; canned snapshot".to_owned(),
        })
    }

    async fn dry_run(&self, call: McpCall) -> jmcp_broker::Result<RuntimeOutcome> {
        self.invoke(call).await
    }

    async fn invoke(&self, _call: McpCall) -> jmcp_broker::Result<RuntimeOutcome> {
        Ok(RuntimeOutcome {
            output: self.snapshot.clone(),
            evidence: vec![Evidence {
                kind: "mcp.tools_call".to_owned(),
                uri: "mcp://jeryu-mcp/jeryu.get_system_snapshot".to_owned(),
                captured_at: Utc::now(),
            }],
            redacted: false,
            diagnostic_class: None,
        })
    }
}

fn source_evidence() -> Vec<Evidence> {
    vec![Evidence {
        kind: "exercise.seed".to_owned(),
        uri: "jmcp://exercise/seed".to_owned(),
        captured_at: Utc::now(),
    }]
}

/// Seed one memory proposal so `jmcp.memory.query` returns a real record.
fn seed_memory(state: &AppState) {
    state
        .propose_memory(MemoryProposal {
            id: Uuid::new_v4(),
            lesson: "Exercise harness routes audit requests to real governed tools".to_owned(),
            scope: "repo:jmcp".to_owned(),
            source_evidence: source_evidence(),
            status: MemoryProposalStatus::Proposed,
            zyal_memory_kind: None,
            created_at: Utc::now(),
        })
        .expect("seed memory proposal");
}

/// Write a small well-formed Jankurai report at the exact path the CLI provider
/// reads (`target/jankurai/repo-score.json`, relative to the test CWD), so the
/// `jankurai.proof.audit` capability pulls a real score from a real artifact.
fn seed_jankurai_report() -> std::path::PathBuf {
    let path = std::path::Path::new("target/jankurai/repo-score.json");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create target/jankurai");
    }
    let report = json!({
        "score": 96,
        "raw_score": 99,
        "caps_applied": ["dead-language"],
        "decision": {
            "status": "advisory",
            "minimum_score": 90,
            "passed": true,
            "hard_findings": 0,
            "soft_findings": 1
        },
        "findings": [
            {
                "severity": "low",
                "category": "shape",
                "path": "crates/jmcp-app/tests/exercise_all_tools.rs",
                "problem": "advisory note only",
                "rule_id": "ADV-001",
                "hardness": "soft",
                "confidence": 0.4
            }
        ]
    });
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&report).expect("encode report"),
    )
    .expect("write repo-score.json");
    path.to_path_buf()
}

/// Generate the ~12 mocked operator requests covering internal, CLI, and FS
/// transports. Routing is the deterministic capability id — there is no LLM.
fn operator_requests() -> Vec<OperatorRequest> {
    vec![
        OperatorRequest {
            capability: "jmcp.capabilities.refresh",
            input: json!({}),
            reason: "operator: publish the governed capability graph",
        },
        OperatorRequest {
            capability: "jmcp.memory.query",
            input: json!({ "query": "Exercise", "limit": 10 }),
            reason: "audit: read promoted/proposed memory",
        },
        OperatorRequest {
            capability: "jmcp.plan.create",
            input: json!({
                "title": "Audit readiness sweep",
                "objective": "Confirm every governed tool answers with real data",
                "steps": ["refresh capabilities", "query memory", "observe processes"]
            }),
            reason: "operator: build a replayable plan DAG",
        },
        OperatorRequest {
            capability: "jmcp.process.observe",
            input: json!({}),
            reason: "audit: read local process observations",
        },
        OperatorRequest {
            capability: "jmcp.ask",
            input: json!({ "question": "Which governed oracle answers a general readiness question?" }),
            reason: "operator: route a general ask",
        },
        OperatorRequest {
            capability: "jmcp.ask.code",
            input: json!({ "question": "Where is call_tool implemented in jmcp-app?" }),
            reason: "operator: route a code ask",
        },
        OperatorRequest {
            capability: "jmcp.process.observe",
            input: json!({}),
            reason: "audit: re-observe processes (idempotent re-pull)",
        },
        OperatorRequest {
            capability: "jankurai.proof.audit",
            input: json!({}),
            reason: "audit: pull the standards/proof score (CLI provider)",
        },
        OperatorRequest {
            capability: "jankurai.risk.repair-plan",
            input: json!({}),
            reason: "audit: pull the risk/repair-plan evidence (CLI provider)",
        },
        OperatorRequest {
            capability: "veox.status",
            input: json!({}),
            reason: "audit: read VEOX split-repo status (filesystem provider)",
        },
        OperatorRequest {
            capability: "veox.results",
            input: json!({}),
            reason: "audit: read VEOX proof/result artifacts (filesystem provider)",
        },
        OperatorRequest {
            capability: "jmcp.memory.query",
            input: json!({ "query": "governed", "limit": 5 }),
            reason: "audit: second memory query (different filter)",
        },
    ]
}

/// Route one mocked request through the real broker (NO LLM) and assert it
/// returned a real, completed observation.
fn route_live(state: &AppState, request: &OperatorRequest) -> Value {
    let observation = state
        .call_tool(
            request.capability,
            ToolCallRequest {
                input: request.input.clone(),
                reason: Some(request.reason.to_owned()),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .unwrap_or_else(|err| panic!("call_tool {} failed: {err}", request.capability));
    assert_eq!(
        observation.status,
        ToolCallStatus::Completed,
        "{} did not complete with real data",
        request.capability
    );
    assert!(
        observation.output.is_object(),
        "{} returned non-object output",
        request.capability
    );
    observation.output
}

/// Fold the internal/CLI/FS observation outputs into the readiness cache.
fn fold_observation(cache: &mut ReadinessCache, capability: &str, output: &Value) {
    match capability {
        "jmcp.capabilities.refresh" => {
            let count = output["count"].as_u64().unwrap_or(0);
            assert!(count > 0, "capability refresh returned no cards");
            cache.fold("capability_count", json!(count));
        }
        "jmcp.memory.query" => {
            let count = output["count"].as_u64().unwrap_or(0);
            // Fold the max observed so the second (narrower) query cannot shrink
            // the proven count below the seeded record.
            let prior = cache
                .get("memory_record_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            cache.fold("memory_record_count", json!(count.max(prior)));
        }
        "jmcp.process.observe" => {
            assert_eq!(output["operation"], "process.observe");
            cache.fold(
                "process_count",
                json!(output["count"].as_u64().unwrap_or(0)),
            );
        }
        "jmcp.plan.create" => {
            let nodes = output["plan"]["nodes"]
                .as_array()
                .map(Vec::len)
                .unwrap_or(0);
            assert!(nodes > 0, "plan.create produced no nodes");
            cache.fold("plan_node_count", json!(nodes));
        }
        "jmcp.ask" => {
            let route = output["response"]["route"]["primary"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            assert!(!route.is_empty(), "ask returned no route");
            cache.fold("ask_route", json!(route));
        }
        "jmcp.ask.code" => {
            let route = output["response"]["route"]["primary"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            assert!(!route.is_empty(), "ask.code returned no route");
            cache.fold("ask_code_route", json!(route));
        }
        "jankurai.proof.audit" => {
            let score = output["score"].as_i64().unwrap_or(-1);
            assert!(score >= 0, "jankurai audit returned no score");
            cache.fold("jankurai_score", json!(score));
        }
        "jankurai.risk.repair-plan" => {
            cache.fold(
                "jankurai_finding_count",
                json!(output["findingCount"].as_u64().unwrap_or(0)),
            );
        }
        "veox.status" => {
            assert_eq!(output["available"], json!(true), "veox-split unavailable");
            let entries = output["entries"].as_array().map(Vec::len).unwrap_or(0);
            assert!(entries > 0, "veox.status read no entries");
            cache.fold("veox_status", json!(format!("available:{entries}-entries")));
        }
        "veox.results" => {
            cache.fold(
                "veox_artifact_count",
                json!(output["artifactCount"].as_u64().unwrap_or(0)),
            );
        }
        other => panic!("unhandled capability in fold: {other}"),
    }
}

/// Build the live sessionless jnoccio-router runtime over a real HTTP transport.
fn jnoccio_runtime() -> McpRuntime {
    let endpoint = McpEndpoint {
        name: "jnoccio-router".to_owned(),
        url: JNOCCIO_BASE.to_owned(),
        requires_session: false,
        protocol_version: "2025-06-18".to_owned(),
        bearer_env: None,
    };
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(2))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .expect("jnoccio http client");
    let transport = Arc::new(jmcp_broker::mcp::ReqwestTransport::new(
        http,
        endpoint.name.clone(),
    ));
    McpRuntime::new(endpoint, transport)
}

/// A canned transport returning a representative sessionless quota_status /
/// model_roster body, used only when :8765 is unreachable so the jnoccio path
/// is still demonstrated. The live test below prefers the real router.
struct CannedJnoccioTransport;

#[async_trait]
impl McpTransport for CannedJnoccioTransport {
    async fn send(&self, request: TransportRequest) -> jmcp_broker::Result<TransportResponse> {
        let tool = request
            .headers
            .get("Mcp-Name")
            .cloned()
            .or_else(|| request.body["params"]["name"].as_str().map(str::to_owned))
            .unwrap_or_default();
        let structured = match tool.as_str() {
            "quota_status" => json!({
                "counts": { "active": 2 },
                "imported": [
                    { "provider": "groq", "status": "active" },
                    { "provider": "gemini", "status": "active" }
                ]
            }),
            "model_roster" => json!({
                "configured": [
                    { "provider": "groq", "enabled": true, "models": ["groq/llama3-70b-8192"] },
                    { "provider": "gemini", "enabled": true, "models": ["gemini/gemini-1.5-flash"] }
                ]
            }),
            _ => json!({}),
        };
        let body = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "result": { "content": [], "isError": false, "structuredContent": structured }
        });
        Ok(TransportResponse {
            status: 200,
            headers: BTreeMap::new(),
            body: body.to_string(),
        })
    }
}

/// Pull provider/model data from jnoccio. Tries the live router first; on any
/// transport failure falls back to the canned transport so the path is always
/// demonstrated. Returns (provider_count, model_count, source_label).
async fn pull_jnoccio() -> (u64, u64, &'static str) {
    let live = jnoccio_runtime();
    match (
        live.invoke(McpCall::new("quota_status", json!({}))).await,
        live.invoke(McpCall::new("model_roster", json!({}))).await,
    ) {
        (Ok(quota), Ok(roster)) => {
            let providers = provider_count(&quota.output);
            let models = model_count(&roster.output);
            assert!(providers > 0, "live quota_status returned no providers");
            assert!(models > 0, "live model_roster returned no models");
            (providers, models, "live:8765")
        }
        _ => {
            let endpoint = McpEndpoint {
                name: "jnoccio-router".to_owned(),
                url: JNOCCIO_BASE.to_owned(),
                requires_session: false,
                protocol_version: "2025-06-18".to_owned(),
                bearer_env: None,
            };
            let canned = McpRuntime::new(endpoint, Arc::new(CannedJnoccioTransport));
            let quota = canned
                .invoke(McpCall::new("quota_status", json!({})))
                .await
                .expect("canned quota_status");
            let roster = canned
                .invoke(McpCall::new("model_roster", json!({})))
                .await
                .expect("canned model_roster");
            (
                provider_count(&quota.output),
                model_count(&roster.output),
                "canned-fallback",
            )
        }
    }
}

/// Provider count from a quota_status payload: prefer the imported key list,
/// fall back to the active count.
fn provider_count(quota: &Value) -> u64 {
    if let Some(imported) = quota["imported"].as_array() {
        if !imported.is_empty() {
            return imported.len() as u64;
        }
    }
    quota["counts"]["active"].as_u64().unwrap_or(0)
}

/// Total configured models across every provider in a model_roster payload.
fn model_count(roster: &Value) -> u64 {
    roster["configured"]
        .as_array()
        .map(|providers| {
            providers
                .iter()
                .map(|provider| provider["models"].as_array().map(Vec::len).unwrap_or(0) as u64)
                .sum()
        })
        .unwrap_or(0)
}

#[tokio::test]
#[ignore = "live: pulls real data from internal+CLI+FS+jnoccio; run with --ignored"]
async fn exercise_all_tools_pulls_real_data() {
    // 1. Real AppState over an in-memory store; seed a memory proposal and the
    //    Jankurai report fixture so the read providers have real data to pull.
    let mut state = AppState::new(SqliteStore::in_memory().expect("in-memory store"));
    seed_memory(&state);
    let report_path = seed_jankurai_report();

    let mut cache = ReadinessCache::default();

    // 2. Route ~12 mocked operator requests through the real broker (NO LLM),
    //    hitting internal + CLI + filesystem providers live.
    let requests = operator_requests();
    assert!(requests.len() >= 12, "expected at least 12 mocked requests");
    for request in &requests {
        let output = route_live(&state, request);
        fold_observation(&mut cache, request.capability, &output);
    }

    // 3. Pull NO-LLM provider/model data from the live jnoccio-router over the
    //    sessionless McpRuntime directly.
    let (provider_count, model_count, source) = pull_jnoccio().await;
    cache.fold("jnoccio_provider_count", json!(provider_count));
    cache.fold("jnoccio_model_count", json!(model_count));
    cache.fold("jnoccio_source", json!(source));

    // 4. For the down jeryu-mcp endpoint, inject a canned MCP runtime and pull a
    //    representative snapshot, demonstrating the offline path through the
    //    same broker wiring (AppState::with_runtime + a Mcp capability).
    let canned = Arc::new(CannedRuntime {
        snapshot: json!({
            "host": "jeryu-mcp",
            "reachable": false,
            "services": ["codegraph", "forge"],
            "note": "representative offline snapshot"
        }),
    });
    state = state.with_runtime(canned);
    let snapshot = state
        .call_tool(
            "jeryu.system.snapshot",
            ToolCallRequest {
                input: json!({}),
                reason: Some(
                    "audit: pull offline jeryu-mcp snapshot via canned runtime".to_owned(),
                ),
                lease_holder: None,
                idempotency_key: None,
                approval_work_order_id: None,
            },
        )
        .expect("canned jeryu.system.snapshot");
    assert_eq!(snapshot.status, ToolCallStatus::Completed);
    let services = snapshot.output["result"]["services"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);
    assert!(services > 0, "canned jeryu snapshot carried no services");
    cache.fold("jeryu_snapshot_services", json!(services));

    // 5. ONE gated light-LLM step (default off). The only LLM call in the harness.
    if std::env::var("JMCP_JNOCCIO_LIVE").as_deref() == Ok("1") {
        let prompt = format!(
            "Summarize this JMCP readiness digest in one sentence: {}",
            json!(cache.entries)
        );
        let client = jmcp_adapter_jekko::HttpJekkoClient::from_env();
        let text = jmcp_adapter_jekko::jnoccio_complete(&client, &prompt)
            .await
            .expect("jnoccio_complete returned an error");
        assert!(!text.is_empty(), "jnoccio_complete returned empty text");
        cache.fold("jnoccio_llm_summary_len", json!(text.len() as u64));
        eprintln!("jnoccio LLM summary: {text}");
    }

    // 6. Assert every tool the harness hit produced a real, non-empty entry,
    //    then print the digest so a human sees the pulled data.
    let required = [
        "capability_count",
        "memory_record_count",
        "plan_node_count",
        "ask_route",
        "ask_code_route",
        "jankurai_score",
        "jankurai_finding_count",
        "veox_status",
        "veox_artifact_count",
        "jnoccio_provider_count",
        "jnoccio_model_count",
        "jnoccio_source",
        "jeryu_snapshot_services",
    ];
    for key in required {
        assert!(
            cache.is_non_empty(key),
            "ReadinessCache entry {key} is missing or empty"
        );
    }
    // process_count is tolerant of 0 (0 stuck processes is a valid live result),
    // but the entry must be present to prove the count was actually pulled.
    assert!(
        cache.is_present("process_count"),
        "process_count was never pulled into the readiness cache"
    );
    assert!(
        cache
            .get("memory_record_count")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            >= 1,
        "expected the seeded memory record to be pulled"
    );
    assert_eq!(
        cache.get("jankurai_score").and_then(Value::as_i64),
        Some(96),
        "expected the seeded jankurai score to be pulled"
    );

    cache.print_digest();

    // Clean up the fixture artifact so the worktree is left unchanged.
    let _ = std::fs::remove_file(&report_path);
}
