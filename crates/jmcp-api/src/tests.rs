use crate::routes_extra::{
    record_voice_session, record_voice_turn, voice_brain_manifest, voice_brain_turn, voice_text,
    voice_turns,
};
use crate::universe::compose_universe;
use crate::PUBLIC_HTTP_ROUTES;
use axum::{
    extract::{Path, State},
    Json,
};
use jmcp_adapter_jeryu::{EcosystemSnapshot, EcosystemTool};
use jmcp_app::AppState;
use jmcp_domain::{
    Evidence, HealthLevel, Lease, ServiceCard, SystemStatus, VoiceTurn, VoiceTurnAudio,
    VoiceTurnMetrics, VoiceTurnState, WorkOrder,
};
use jmcp_store::SqliteStore;
use serde_json::json;
use uuid::Uuid;

fn live_ecosystem() -> EcosystemSnapshot {
    EcosystemSnapshot {
        tools: vec![
            EcosystemTool {
                name: "jeryu.repo.adopt".to_owned(),
                class_name: "repository governance".to_owned(),
                conformance: "C1 constrained".to_owned(),
                side_effects: "local git remote".to_owned(),
                data_classes: vec!["repo".to_owned(), "policy".to_owned()],
                repo: Some("Jeryu".to_owned()),
                provider: Some("jeryu".to_owned()),
                health: Some("watch".to_owned()),
                depends_on: vec!["git.remote".to_owned()],
                queue: Some(1),
            },
            EcosystemTool {
                name: "jekko.run_headless".to_owned(),
                class_name: "worker execution".to_owned(),
                conformance: "C1 leased".to_owned(),
                side_effects: "tool calls".to_owned(),
                data_classes: vec!["prompt".to_owned(), "diff".to_owned()],
                repo: Some("Jekko".to_owned()),
                provider: Some("jekko".to_owned()),
                health: Some("nominal".to_owned()),
                depends_on: vec!["jeryu.repo.adopt".to_owned()],
                queue: Some(0),
            },
            EcosystemTool {
                name: "jailgun.run_agent".to_owned(),
                class_name: "bounded agent execution".to_owned(),
                conformance: "C1 leased".to_owned(),
                side_effects: "Jailgun HTTP ingest".to_owned(),
                data_classes: vec!["prompt_ref".to_owned(), "receipts".to_owned()],
                repo: Some("Jailgun".to_owned()),
                provider: Some("jailgun".to_owned()),
                health: Some("nominal".to_owned()),
                depends_on: vec!["jailgun.api.runs".to_owned()],
                queue: Some(0),
            },
        ],
        repos: Vec::new(),
        live: true,
        degraded_reason: String::new(),
    }
}

fn repo_work_order(repo: &str, branch: &str, pool: &str) -> WorkOrder {
    WorkOrder::submit(
        format!("repo/{repo}/main"),
        format!("{repo}.sync"),
        json!({
            "repo": repo,
            "branch": branch,
            "pool": pool
        }),
    )
}

#[test]
fn universe_payload_combines_bootstrap_and_ecosystem() {
    let jeryu = repo_work_order("Jeryu", "main", "jeryu-pool");
    let jekko = repo_work_order("Jekko", "jmcp/bridge-quarantine", "jekko-pool");
    let jankurai = repo_work_order("Jankurai", "policy/replay-ratchet", "jankurai-pool");
    let jailgun = repo_work_order("Jailgun", "main", "jailgun-pool");
    let payload = compose_universe(
        vec![
            SystemStatus {
                name: "jeryu".to_owned(),
                role: "evidence runner".to_owned(),
                health: HealthLevel::Watch,
                jcp: "1.0.0".to_owned(),
                latency: "42ms".to_owned(),
            },
            SystemStatus {
                name: "jekko".to_owned(),
                role: "headless worker".to_owned(),
                health: HealthLevel::Nominal,
                jcp: "1.0.0".to_owned(),
                latency: "25ms".to_owned(),
            },
            SystemStatus {
                name: "jankurai".to_owned(),
                role: "standards memory".to_owned(),
                health: HealthLevel::Nominal,
                jcp: "1.0.0".to_owned(),
                latency: "local-cli".to_owned(),
            },
            SystemStatus {
                name: "jailgun".to_owned(),
                role: "bounded ChatGPT capture".to_owned(),
                health: HealthLevel::Nominal,
                jcp: "adapter".to_owned(),
                latency: "http://127.0.0.1:8787".to_owned(),
            },
        ],
        vec![
            ServiceCard {
                name: "jeryu".to_owned(),
                version: "0.1.0".to_owned(),
                subjects: vec!["*/jeryu/*".to_owned()],
                capabilities: vec!["health".to_owned()],
            },
            ServiceCard {
                name: "jekko".to_owned(),
                version: "0.1.0".to_owned(),
                subjects: vec!["*/jekko/*".to_owned()],
                capabilities: vec!["headless".to_owned()],
            },
            ServiceCard {
                name: "jankurai".to_owned(),
                version: "0.1.0".to_owned(),
                subjects: vec!["*/jankurai/*".to_owned()],
                capabilities: vec!["local-cli".to_owned()],
            },
            ServiceCard {
                name: "jailgun".to_owned(),
                version: "0.1.0".to_owned(),
                subjects: vec!["*/jailgun/*".to_owned()],
                capabilities: vec!["run-agent".to_owned(), "review-packet".to_owned()],
            },
        ],
        vec![
            jeryu.clone(),
            jekko.clone(),
            jankurai.clone(),
            jailgun.clone(),
        ],
        vec![
            Lease {
                work_order_id: jeryu.id,
                holder: "jeryu-pool".to_owned(),
                expires_at: chrono::Utc::now() + chrono::Duration::minutes(10),
            },
            Lease {
                work_order_id: jekko.id,
                holder: "jekko-pool".to_owned(),
                expires_at: chrono::Utc::now() + chrono::Duration::minutes(10),
            },
            Lease {
                work_order_id: jankurai.id,
                holder: "jankurai-pool".to_owned(),
                expires_at: chrono::Utc::now() + chrono::Duration::minutes(10),
            },
            Lease {
                work_order_id: jailgun.id,
                holder: "jailgun-pool".to_owned(),
                expires_at: chrono::Utc::now() + chrono::Duration::minutes(10),
            },
        ],
        live_ecosystem(),
    );

    assert!(payload.live);
    assert_eq!(payload.bootstrap_tui.observed_coverage, 100);
    assert!(payload
        .bootstrap_tui
        .active_repos
        .iter()
        .any(|repo| repo.repo == "Jeryu"));
    let jeryu = payload
        .bootstrap_tui
        .repo_scores
        .iter()
        .find(|repo| repo.repo == "Jeryu")
        .expect("jeryu repo score present");
    assert_eq!(jeryu.current_task, "Jeryu.sync");
    assert_eq!(jeryu.branch, "main");
    assert_eq!(jeryu.pool, "jeryu-pool");
    assert!(payload
        .bootstrap_tui
        .placements
        .iter()
        .any(|placement| placement.agent == "Jeryu" && placement.branch == "main"));
    assert!(payload
        .bootstrap_tui
        .active_repos
        .iter()
        .any(|repo| repo.repo == "Jailgun"));
}

#[test]
fn universe_payload_reports_degraded_slices() {
    let payload = compose_universe(
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        EcosystemSnapshot::degraded("jeryu unreachable: connection refused"),
    );

    assert!(!payload.live);
    assert!(!payload.bootstrap_tui.live);
    assert!(payload
        .bootstrap_tui
        .degraded_reason
        .as_deref()
        .expect("bootstrap reason")
        .contains("current task not observed"));
    assert!(payload
        .bootstrap_tui
        .degraded_slices
        .iter()
        .any(|slice| slice.name == "ecosystem"
            && slice
                .degraded_reason
                .as_deref()
                .unwrap_or_default()
                .contains("connection refused")));
}

#[tokio::test]
async fn voice_brain_manifest_includes_authoritative_catalogs() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let Json(manifest) = voice_brain_manifest(State(state))
        .await
        .expect("voice brain manifest");

    assert_eq!(manifest["authority"], "jmcp-core");
    assert_eq!(manifest["system"], "JMCP");
    assert!(manifest["manifestHash"]
        .as_str()
        .expect("manifest hash")
        .starts_with("sha256:"));
    assert!(manifest["generatedAt"].as_str().is_some());

    let routes = manifest["publicRoutes"].as_array().expect("routes");
    for route in PUBLIC_HTTP_ROUTES {
        assert!(
            routes.iter().any(|value| value.as_str() == Some(*route)),
            "missing public route {route}"
        );
    }

    let command_routes = manifest["commands"]
        .as_array()
        .expect("commands")
        .iter()
        .filter_map(|command| command["route"].as_str())
        .collect::<Vec<_>>();
    assert!(command_routes.contains(&"/approvals/approve"));
    assert!(command_routes.contains(&"/microtasks/{id}/submit"));
    assert!(command_routes.contains(&"/voice/brain/turns/{id}"));

    let microtask_ids = manifest["microtasks"]
        .as_array()
        .expect("microtasks")
        .iter()
        .filter_map(|microtask| microtask["id"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(microtask_ids.len(), 7);
    assert!(microtask_ids.contains(&"router.tool-build-probe"));
    assert!(microtask_ids.contains(&"local-speech.inventory-asr-tts"));

    let action_ids = manifest["autonomousActions"]
        .as_array()
        .expect("autonomous actions")
        .iter()
        .filter_map(|action| action["id"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(action_ids.len(), 3);
    assert!(action_ids.contains(&"repo-bank-bug-scan"));
    assert!(action_ids.contains(&"harden-jekko-with-jailgun"));

    let service_cards = manifest["serviceCards"]
        .as_array()
        .expect("service cards")
        .iter()
        .filter_map(|card| card["name"].as_str())
        .collect::<Vec<_>>();
    assert!(service_cards.contains(&"jeryu"));
    assert!(service_cards.contains(&"jankurai"));
    assert!(service_cards.contains(&"jekko"));
    assert!(service_cards.contains(&"jailgun"));

    let adapters = manifest["adapters"]
        .as_array()
        .expect("adapters")
        .iter()
        .filter_map(|adapter| adapter["name"].as_str())
        .collect::<Vec<_>>();
    assert!(adapters.contains(&"jmcp.microtask-planner"));
    assert!(adapters.contains(&"local-speech"));

    let approval_required = manifest["toolPolicy"]["approvalRequiredFor"]
        .as_array()
        .expect("approval policy")
        .iter()
        .filter_map(|item| item.as_str())
        .collect::<Vec<_>>();
    assert!(approval_required.contains(&"durable_state_mutation"));
    assert!(approval_required.contains(&"tool_execution"));
    assert_eq!(
        manifest["ledgers"]["rawAudioBytesPersistedToCore"],
        serde_json::Value::Bool(false)
    );
    assert!(manifest["spokenAliases"]["JMCP"]
        .as_array()
        .expect("jmcp aliases")
        .iter()
        .any(|alias| alias.as_str() == Some("JPMC")));
    assert!(manifest["mcpTools"]
        .as_array()
        .expect("mcp tools")
        .iter()
        .any(|tool| tool["id"] == "jnoccio-router.tool-build-probe"));
}

#[tokio::test]
async fn voice_brain_manifest_hash_is_stable_for_stable_state() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let Json(first) = voice_brain_manifest(State(state.clone()))
        .await
        .expect("first manifest");
    let Json(second) = voice_brain_manifest(State(state))
        .await
        .expect("second manifest");

    assert_eq!(first["manifestHash"], second["manifestHash"]);
}

#[tokio::test]
async fn voice_turn_routes_record_list_and_brain_lookup_turn_records() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let turn = VoiceTurn {
        id: Uuid::new_v4(),
        turn_id: "turn-route".to_owned(),
        session_id: Some("session-route".to_owned()),
        channel: "voice".to_owned(),
        speaker_id: "jmcp-voiced".to_owned(),
        state: VoiceTurnState::Completed,
        transcript: "route level turn".to_owned(),
        reply: "route level reply".to_owned(),
        confidence: 0.99,
        tool_policy_decision: Some("allowed".to_owned()),
        tool_name: Some("local-llm".to_owned()),
        confirmation_required: false,
        confirmation_evidence: vec![Evidence {
            kind: "voice.transcript".to_owned(),
            uri: "sha256:turn-route".to_owned(),
            captured_at: anchor,
        }],
        audio: VoiceTurnAudio {
            input_hash: Some("sha256:input-route".to_owned()),
            input_ref: Some("/tmp/route-input.wav".to_owned()),
            input_sample_rate: Some(16_000),
            output_hash: Some("sha256:output-route".to_owned()),
            output_ref: Some("/tmp/route-output.wav".to_owned()),
            output_sample_rate: Some(48_000),
            fallback_voice: false,
            voice_profile_hash: Some("sha256:profile-route".to_owned()),
        },
        metrics: VoiceTurnMetrics {
            first_token_latency_ms: Some(90.0),
            first_audio_latency_ms: Some(190.0),
            asr_rtf: Some(0.4),
            tts_rtf: Some(0.7),
            underruns: 0,
            clipping_count: 0,
        },
        error_class: None,
        created_at: anchor,
        updated_at: anchor,
        completed_at: Some(anchor),
    };
    let session = jmcp_domain::VoiceSession {
        id: Uuid::new_v4(),
        work_order_id: None,
        channel: "telegram".to_owned(),
        transcript: "approve the deployment".to_owned(),
        confidence: 0.9,
        candidate: jmcp_domain::VoiceCandidate {
            decision: jmcp_domain::ApprovalDecision::Approved,
            risk: jmcp_domain::VoiceRiskLevel::High,
            confirmation_token: Some("alpha".to_owned()),
        },
        confirmation_evidence: Vec::new(),
        state: jmcp_domain::VoiceSessionState::Confirmed,
        created_at: anchor,
        updated_at: anchor,
    };

    let Json(recorded_turn) = record_voice_turn(State(state.clone()), Json(turn.clone()))
        .await
        .expect("record turn");
    assert_eq!(recorded_turn, json!(turn));

    let Json(recorded_session) = record_voice_session(State(state.clone()), Json(session.clone()))
        .await
        .expect("record session");
    assert_eq!(recorded_session, json!(session));

    let Json(listed_turns) = voice_turns(State(state.clone())).await.expect("list turns");
    assert_eq!(listed_turns.as_array().unwrap().len(), 1);
    assert_eq!(listed_turns.as_array().unwrap()[0]["turnId"], "turn-route");

    let Json(brain_turn) = voice_brain_turn(State(state), Path(turn.id.to_string()))
        .await
        .expect("lookup turn");
    assert_eq!(brain_turn["turn"]["turnId"], "turn-route");
    assert_eq!(brain_turn["authority"], "jmcp-core");
}

#[tokio::test]
async fn voice_text_projection_prefers_turns_and_handles_interrupted_and_completed_states() {
    let state = AppState::new(SqliteStore::in_memory().unwrap());
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let completed = VoiceTurn {
        id: Uuid::new_v4(),
        turn_id: "turn-completed".to_owned(),
        session_id: Some("session-completed".to_owned()),
        channel: "voice".to_owned(),
        speaker_id: "jmcp-voiced".to_owned(),
        state: VoiceTurnState::Completed,
        transcript: "say hello".to_owned(),
        reply: "hello".to_owned(),
        confidence: 0.95,
        tool_policy_decision: Some("allowed".to_owned()),
        tool_name: Some("local-llm".to_owned()),
        confirmation_required: false,
        confirmation_evidence: vec![Evidence {
            kind: "voice.transcript".to_owned(),
            uri: "sha256:completed".to_owned(),
            captured_at: anchor,
        }],
        audio: VoiceTurnAudio {
            input_hash: Some("sha256:input-completed".to_owned()),
            input_ref: Some("/tmp/completed-input.wav".to_owned()),
            input_sample_rate: Some(16_000),
            output_hash: Some("sha256:output-completed".to_owned()),
            output_ref: Some("/tmp/completed-output.wav".to_owned()),
            output_sample_rate: Some(48_000),
            fallback_voice: false,
            voice_profile_hash: Some("sha256:profile-completed".to_owned()),
        },
        metrics: VoiceTurnMetrics {
            first_token_latency_ms: Some(100.0),
            first_audio_latency_ms: Some(250.0),
            asr_rtf: Some(0.3),
            tts_rtf: Some(0.6),
            underruns: 0,
            clipping_count: 0,
        },
        error_class: None,
        created_at: anchor,
        updated_at: anchor,
        completed_at: Some(anchor),
    };
    let interrupted = VoiceTurn {
        id: Uuid::new_v4(),
        turn_id: "turn-interrupted".to_owned(),
        session_id: Some("session-interrupted".to_owned()),
        channel: "text".to_owned(),
        speaker_id: "assistant".to_owned(),
        state: VoiceTurnState::Interrupted,
        transcript: "pause the bridge write lease".to_owned(),
        reply: String::new(),
        confidence: 0.72,
        tool_policy_decision: Some("requires_confirmation".to_owned()),
        tool_name: None,
        confirmation_required: true,
        confirmation_evidence: vec![Evidence {
            kind: "voice.transcript".to_owned(),
            uri: "sha256:interrupted".to_owned(),
            captured_at: anchor,
        }],
        audio: VoiceTurnAudio {
            input_hash: Some("sha256:input-interrupted".to_owned()),
            input_ref: Some("/tmp/interrupted-input.wav".to_owned()),
            input_sample_rate: Some(16_000),
            output_hash: None,
            output_ref: None,
            output_sample_rate: None,
            fallback_voice: true,
            voice_profile_hash: Some("sha256:profile-interrupted".to_owned()),
        },
        metrics: VoiceTurnMetrics {
            first_token_latency_ms: Some(130.0),
            first_audio_latency_ms: None,
            asr_rtf: Some(0.5),
            tts_rtf: None,
            underruns: 1,
            clipping_count: 1,
        },
        error_class: Some("barge_in".to_owned()),
        created_at: anchor,
        updated_at: anchor + chrono::Duration::seconds(1),
        completed_at: Some(anchor + chrono::Duration::seconds(1)),
    };

    state.record_voice_turn(&completed).unwrap();
    state.record_voice_turn(&interrupted).unwrap();

    let Json(threads) = voice_text(State(state)).await.expect("voice text");
    let threads = threads.as_array().expect("voice text array");
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0]["interaction_id"], "turn-interrupted");
    assert_eq!(threads[0]["voice_state"], "denied");
    assert_eq!(threads[0]["requires_response"], true);
    assert_eq!(threads[1]["interaction_id"], "turn-completed");
    assert_eq!(threads[1]["voice_state"], "confirmed");
    assert_eq!(threads[1]["summary"], "hello");
}
