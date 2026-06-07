use crate::routes::internal_error;
use crate::universe::compose_universe;
use crate::{CONTRACT_HEADER, PUBLIC_HTTP_ROUTES, PUBLIC_STREAM_CHANNELS};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode},
    response::sse::{Event, Sse},
    response::IntoResponse,
    Json,
};
use chrono::Utc;
use jmcp_adapter_jeryu::{EcosystemSnapshot, HttpJeryuClient, JeryuEcosystem};
use jmcp_app::AppState;
use jmcp_domain::{
    AdapterHealth, AttentionPacket, IncidentRecord, InventoryCard, MemoryRecord, PromotionDecision,
    VoiceSession, VoiceTurn,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{convert::Infallible, time::Duration};
use tokio_stream::{wrappers::IntervalStream, StreamExt};

#[derive(Debug, Deserialize)]
pub(crate) struct EventsQuery {
    after: Option<i64>,
}

pub(crate) async fn voice_sessions(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let sessions = state.voice_sessions().map_err(internal_error)?;
    Ok(Json(json!(sessions)))
}

pub(crate) async fn voice_turns(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let turns = state.voice_turns().map_err(internal_error)?;
    Ok(Json(json!(turns)))
}

pub(crate) async fn voice_text(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let threads = state.voice_text().map_err(internal_error)?;
    Ok(Json(json!(threads)))
}

pub(crate) async fn runtime(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let systems = state.systems();
    let adapters = blocking_adapter_health(state.clone())
        .await
        .map_err(internal_error)?;
    let replay = state.replay_summary().map_err(internal_error)?;

    Ok(Json(json!({
        "system": "JMCP",
        "protocol": "JCP/1.0.0",
        "transportProfile": "JPCM",
        "authority": {
            "approvals": "jmcp-core",
            "toolPolicy": "jmcp-core",
            "ledgers": "jmcp-core",
            "durableTurnState": "jmcp-core"
        },
        "contract": {
            "route": "/contract",
            "header": "X-JMCP-Contract",
            "value": CONTRACT_HEADER
        },
        "streams": {
            "events": "/events",
            "jituxSession": "/jitux/sessions/{id}/stream"
        },
        "systems": systems,
        "serviceCards": state.service_cards(),
        "workOrders": state.list_work_orders().map_err(internal_error)?,
        "approvals": state.list_approvals().map_err(internal_error)?,
        "approvalChallenges": state.list_approval_challenges().map_err(internal_error)?,
        "voiceTurns": state.voice_turns().map_err(internal_error)?,
        "voiceSessions": state.voice_sessions().map_err(internal_error)?,
        "attentionPackets": state.attention_inbox().map_err(internal_error)?,
        "memoryRecords": state.memory_records().map_err(internal_error)?,
        "inventoryCards": state.inventory_cards().map_err(internal_error)?,
        "incidents": state.incident_records().map_err(internal_error)?,
        "adapters": adapter_manifest(adapters),
        "replay": replay
    })))
}

pub(crate) async fn contract() -> impl IntoResponse {
    let mut response = Json(json!({
        "system": "JMCP",
        "protocol": "JCP/1.0.0",
        "transportProfile": "JPCM",
        "contractHeader": "X-JMCP-Contract",
        "contractHeaderValue": CONTRACT_HEADER,
        "routes": PUBLIC_HTTP_ROUTES,
        "authorityRoutes": [
            "/voice/turns",
            "/voice/brain/manifest",
            "/voice/brain/approvals",
            "/voice/brain/tool-policy",
            "/voice/brain/ledgers",
            "/voice/brain/turns/{id}"
        ],
        "streamChannels": PUBLIC_STREAM_CHANNELS,
        "artifacts": {
            "openapi": "contracts/openapi/jmcp-api.openapi.yaml",
            "asyncapi": "contracts/asyncapi/jmcp-streams.asyncapi.yaml"
        }
    }))
    .into_response();
    response
        .headers_mut()
        .insert("X-JMCP-Contract", HeaderValue::from_static(CONTRACT_HEADER));
    response
}

pub(crate) async fn record_voice_session(
    State(state): State<AppState>,
    Json(session): Json<VoiceSession>,
) -> Result<Json<Value>, (StatusCode, String)> {
    state
        .record_voice_session(&session)
        .map_err(internal_error)?;
    Ok(Json(json!(session)))
}

pub(crate) async fn record_voice_turn(
    State(state): State<AppState>,
    Json(turn): Json<VoiceTurn>,
) -> Result<Json<Value>, (StatusCode, String)> {
    state.record_voice_turn(&turn).map_err(internal_error)?;
    Ok(Json(json!(turn)))
}

pub(crate) async fn voice_brain_manifest(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let adapters = blocking_adapter_health(state.clone())
        .await
        .map_err(internal_error)?;
    let body = json!({
        "system": "JMCP",
        "protocol": "JCP/1.0.0",
        "transportProfile": "JPCM",
        "authority": "jmcp-core",
        "publicRoutes": PUBLIC_HTTP_ROUTES,
        "streamChannels": PUBLIC_STREAM_CHANNELS,
        "commands": voice_brain_command_catalog(),
        "terms": voice_brain_terms(),
        "spokenAliases": voice_brain_spoken_aliases(),
        "mcpTools": voice_brain_mcp_tools(),
        "microtasks": state.list_microtasks().map_err(internal_error)?,
        "autonomousActions": state.list_autonomous_actions().map_err(internal_error)?,
        "serviceCards": state.service_cards(),
        "systems": state.systems(),
        "adapters": adapters,
        "toolPolicy": voice_brain_tool_policy_value(),
        "ledgers": {
            "authority": "jmcp-core",
            "effects": "/effects",
            "approvals": "/approvals",
            "approvalChallenges": "/approval-challenges",
            "replay": "/replay",
            "voiceTurns": "/voice/turns",
            "rawAudioBytesPersistedToCore": false
        },
        "liveState": {
            "workOrders": state.list_work_orders().map_err(internal_error)?.len(),
            "approvals": state.list_approvals().map_err(internal_error)?.len(),
            "approvalChallenges": state.list_approval_challenges().map_err(internal_error)?.len(),
            "voiceTurns": state.voice_turns().map_err(internal_error)?.len(),
            "voiceSessions": state.voice_sessions().map_err(internal_error)?.len(),
            "replay": state.replay_summary().map_err(internal_error)?
        }
    });
    let hash_body = json!({
        "system": body["system"].clone(),
        "protocol": body["protocol"].clone(),
        "transportProfile": body["transportProfile"].clone(),
        "authority": body["authority"].clone(),
        "publicRoutes": body["publicRoutes"].clone(),
        "streamChannels": body["streamChannels"].clone(),
        "commands": body["commands"].clone(),
        "terms": body["terms"].clone(),
        "spokenAliases": body["spokenAliases"].clone(),
        "mcpTools": body["mcpTools"].clone(),
        "microtasks": body["microtasks"].clone(),
        "autonomousActions": body["autonomousActions"].clone(),
        "serviceCards": body["serviceCards"].clone(),
        "toolPolicy": body["toolPolicy"].clone(),
        "ledgers": body["ledgers"].clone()
    });
    let manifest_hash = voice_brain_manifest_hash(&hash_body);
    let mut manifest = body;
    if let Value::Object(map) = &mut manifest {
        map.insert("manifestHash".to_owned(), json!(manifest_hash));
        map.insert("generatedAt".to_owned(), json!(Utc::now().to_rfc3339()));
    }
    Ok(Json(manifest))
}

pub(crate) async fn attention_inbox(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let packets = state.attention_inbox().map_err(internal_error)?;
    Ok(Json(json!(packets)))
}

pub(crate) async fn record_attention_packet(
    State(state): State<AppState>,
    Json(packet): Json<AttentionPacket>,
) -> Result<Json<Value>, (StatusCode, String)> {
    state
        .record_attention_packet(&packet)
        .map_err(internal_error)?;
    Ok(Json(json!(packet)))
}

pub(crate) async fn memory_records(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let records = state.memory_records().map_err(internal_error)?;
    Ok(Json(json!(records)))
}

pub(crate) async fn record_memory_record(
    State(state): State<AppState>,
    Json(record): Json<MemoryRecord>,
) -> Result<Json<Value>, (StatusCode, String)> {
    state
        .record_memory_record(&record)
        .map_err(internal_error)?;
    Ok(Json(json!(record)))
}

pub(crate) async fn inventory_cards(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let cards = state.inventory_cards().map_err(internal_error)?;
    Ok(Json(json!(cards)))
}

pub(crate) async fn record_inventory_card(
    State(state): State<AppState>,
    Json(card): Json<InventoryCard>,
) -> Result<Json<Value>, (StatusCode, String)> {
    state.record_inventory_card(&card).map_err(internal_error)?;
    Ok(Json(json!(card)))
}

pub(crate) async fn promotion_decisions(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let decisions = state.promotion_decisions().map_err(internal_error)?;
    Ok(Json(json!(decisions)))
}

pub(crate) async fn record_promotion_decision(
    State(state): State<AppState>,
    Json(decision): Json<PromotionDecision>,
) -> Result<Json<Value>, (StatusCode, String)> {
    state
        .record_promotion_decision(&decision)
        .map_err(internal_error)?;
    Ok(Json(json!(decision)))
}

pub(crate) async fn incident_records(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let incidents = state.incident_records().map_err(internal_error)?;
    Ok(Json(json!(incidents)))
}

pub(crate) async fn record_incident_record(
    State(state): State<AppState>,
    Json(incident): Json<IncidentRecord>,
) -> Result<Json<Value>, (StatusCode, String)> {
    state
        .record_incident_record(&incident)
        .map_err(internal_error)?;
    Ok(Json(json!(incident)))
}

pub(crate) async fn adapters(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let health = blocking_adapter_health(state.clone())
        .await
        .map_err(internal_error)?;
    Ok(Json(json!({
        "service_cards": state.service_cards(),
        "health": health,
    })))
}

pub(crate) async fn ecosystem() -> Json<Value> {
    let client = HttpJeryuClient::from_env();
    let snapshot = match client.ecosystem().await {
        Ok(snapshot) => snapshot,
        Err(err) => EcosystemSnapshot::degraded(format!("jeryu ecosystem error: {err}")),
    };
    Json(json!(snapshot))
}

pub(crate) async fn universe(State(state): State<AppState>) -> Json<Value> {
    let client = HttpJeryuClient::from_env();
    let ecosystem = match client.ecosystem().await {
        Ok(snapshot) => snapshot,
        Err(err) => EcosystemSnapshot::degraded(format!("jeryu ecosystem error: {err}")),
    };

    let systems = state.systems();
    let service_cards = state.service_cards();
    let work_orders = state.list_work_orders().unwrap_or_else(|_| Vec::new());
    let leases = state.list_leases().unwrap_or_else(|_| Vec::new());

    let universe = compose_universe(systems, service_cards, work_orders, leases, ecosystem);
    Json(json!(universe))
}

pub(crate) async fn effects(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    Ok(Json(state.list_effects().map_err(internal_error)?))
}

pub(crate) async fn replay(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    Ok(Json(state.replay_summary().map_err(internal_error)?))
}

pub(crate) async fn replay_now(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let checkpoint = state.replay_from_events().map_err(internal_error)?;
    Ok(Json(json!(checkpoint)))
}

pub(crate) async fn voice_brain_tool_policy() -> Json<Value> {
    Json(voice_brain_tool_policy_value())
}

fn voice_brain_tool_policy_value() -> Value {
    json!({
        "authority": "jmcp-core",
        "approvalRequiredFor": [
            "durable_state_mutation",
            "external_endpoint_call",
            "user_visible_output_release",
            "tool_execution"
        ],
        "browserMay": ["capture_microphone", "play_audio", "render_runtime_state"],
        "browserMustNot": [
            "approve_tool_calls",
            "write_effect_ledgers",
            "persist_durable_turn_state",
            "bypass_jmcp_approval_policy"
        ]
    })
}

pub(crate) async fn voice_brain_ledgers(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    Ok(Json(json!({
        "authority": "jmcp-core",
        "effects": state.list_effects().map_err(internal_error)?,
        "approvals": state.list_approvals().map_err(internal_error)?,
        "replay": state.replay_summary().map_err(internal_error)?,
        "turns": state.voice_turns().map_err(internal_error)?,
        "voiceSessions": state.voice_sessions().map_err(internal_error)?
    })))
}

pub(crate) async fn voice_brain_turn(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let turns = state.voice_turns().map_err(internal_error)?;
    let turn = turns
        .into_iter()
        .find(|turn| turn.id.to_string() == id || turn.turn_id == id)
        .ok_or((StatusCode::NOT_FOUND, format!("voice turn not found: {id}")))?;
    Ok(Json(json!({
        "authority": "jmcp-core",
        "turn": turn
    })))
}

pub(crate) async fn jitux_session_stream(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let mut tick = 0_u64;
    let stream =
        IntervalStream::new(tokio::time::interval(Duration::from_secs(1))).map(move |_| {
            tick += 1;
            let event_name = if tick == 1 {
                "jitux.session.snapshot"
            } else {
                "jitux.session.heartbeat"
            };
            let payload = json!({
                "sessionId": session_id,
                "sequence": tick,
                "event": event_name,
                "authority": {
                    "approvals": "jmcp-core",
                    "toolPolicy": "jmcp-core",
                    "ledgers": "jmcp-core",
                    "durableTurnState": "jmcp-core"
                },
                "runtime": {
                    "workOrders": state.list_work_orders().map(|items| items.len()).unwrap_or(0),
                    "approvals": state.list_approvals().map(|items| items.len()).unwrap_or(0),
                    "voiceTurns": state.voice_turns().map(|items| items.len()).unwrap_or(0)
                }
            });
            Ok(Event::default()
                .event("jitux.frame")
                .data(payload.to_string()))
        });
    Sse::new(stream)
}

pub(crate) async fn events(
    State(state): State<AppState>,
    Query(query): Query<EventsQuery>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let mut after = match query.after {
        Some(after) => after,
        None => 0,
    };
    let stream =
        IntervalStream::new(tokio::time::interval(Duration::from_secs(1))).map(move |_| {
            let events = match state.events_after(after) {
                Ok(events) => events,
                Err(_) => Vec::new(),
            };
            if let Some(last) = events.last() {
                after = last.id;
            }
            let data = match serde_json::to_string(&events) {
                Ok(data) => data,
                Err(_) => "[]".to_owned(),
            };
            Ok(Event::default().event("jmcp.events").data(data))
        });
    Sse::new(stream)
}

pub(crate) async fn blocking_adapter_health(
    state: AppState,
) -> Result<Vec<AdapterHealth>, anyhow::Error> {
    let health = tokio::task::spawn_blocking(move || state.list_adapter_health())
        .await
        .map_err(|err| anyhow::anyhow!("adapter health task failed: {err}"))?;
    Ok(health?)
}

fn voice_brain_manifest_hash(body: &Value) -> String {
    jcp_core::payload_hash(body)
}

fn adapter_manifest(adapters: Vec<AdapterHealth>) -> Value {
    Value::Array(
        adapters
            .into_iter()
            .map(|adapter| {
                json!({
                    "name": adapter.name,
                    "health": adapter.health,
                    "endpoint": adapter.endpoint,
                    "detail": adapter.detail
                })
            })
            .collect(),
    )
}

fn voice_brain_command_catalog() -> Value {
    json!([
        read_command(
            "status.health",
            "Health and status",
            "GET",
            "/health",
            ["health", "status", "jmcp status", "core health"]
        ),
        read_command(
            "runtime.summary",
            "Runtime summary",
            "GET",
            "/runtime",
            ["runtime", "voice state", "control plane state"]
        ),
        read_command(
            "work_orders.list",
            "List work orders",
            "GET",
            "/work-orders",
            ["work orders", "list work orders", "jobs"]
        ),
        read_command(
            "work_orders.get",
            "Get work order status",
            "GET",
            "/work-orders/{id}",
            ["work order status", "lookup work order"]
        ),
        read_command(
            "approvals.list",
            "List approvals",
            "GET",
            "/approvals",
            ["approvals", "list approvals", "pending approvals"]
        ),
        write_command(
            "approvals.approve_token",
            "Approve by token",
            "POST",
            "/approvals/approve",
            "approval_token",
            "spoken approval token required",
            ["approve token", "approve approval token"]
        ),
        write_command(
            "approvals.deny_token",
            "Deny by token",
            "POST",
            "/approvals/deny",
            "approval_token",
            "spoken approval token required",
            ["deny token", "reject token"]
        ),
        read_command(
            "microtasks.list",
            "List microtasks",
            "GET",
            "/microtasks",
            ["microtasks", "list microtasks", "micro task catalog"]
        ),
        write_command(
            "microtasks.submit",
            "Submit microtask",
            "POST",
            "/microtasks/{id}/submit",
            "durable_state_mutation",
            "explicit confirmation required before submit",
            ["run microtask", "submit microtask", "queue microtask"]
        ),
        read_command(
            "autonomous_actions.list",
            "List autonomous actions",
            "GET",
            "/autonomous-actions",
            ["autonomous actions", "full auto actions", "zyal actions"]
        ),
        write_command(
            "autonomous_actions.submit",
            "Submit autonomous action",
            "POST",
            "/autonomous-actions/{id}/submit",
            "durable_state_mutation",
            "explicit confirmation required before submit",
            [
                "run autonomous action",
                "start zyal action",
                "run full auto action"
            ]
        ),
        write_command(
            "autonomous_actions.queue_microtasks",
            "Queue autonomous action microtasks",
            "POST",
            "/autonomous-actions/{id}/queue-microtasks",
            "durable_state_mutation",
            "explicit confirmation required before queueing",
            [
                "queue autonomous microtasks",
                "break action into microtasks"
            ]
        ),
        read_command(
            "evidence.list",
            "List evidence",
            "GET",
            "/evidence",
            ["evidence", "show evidence"]
        ),
        read_command(
            "replay.status",
            "Replay status",
            "GET",
            "/replay",
            ["replay", "replay status"]
        ),
        write_command(
            "replay.now",
            "Run replay now",
            "POST",
            "/replay",
            "durable_state_mutation",
            "explicit confirmation required before replay",
            ["replay now", "run replay"]
        ),
        read_command(
            "universe.get",
            "Universe state",
            "GET",
            "/universe",
            ["universe", "show universe"]
        ),
        read_command(
            "adapters.list",
            "Adapter state",
            "GET",
            "/adapters",
            ["adapters", "adapter health"]
        ),
        read_command(
            "ecosystem.get",
            "Ecosystem state",
            "GET",
            "/ecosystem",
            ["ecosystem", "jeryu ecosystem"]
        ),
        read_command(
            "memory.list",
            "Memory records",
            "GET",
            "/memory",
            ["memory", "memory records"]
        ),
        read_command(
            "effects.list",
            "Effect ledgers",
            "GET",
            "/effects",
            ["effects", "effect ledger", "ledgers"]
        ),
        read_command(
            "leases.list",
            "Leases",
            "GET",
            "/leases",
            ["leases", "active leases"]
        ),
        read_command(
            "voice_turns.get",
            "Voice turn lookup",
            "GET",
            "/voice/brain/turns/{id}",
            ["voice turn", "lookup voice turn"]
        )
    ])
}

fn read_command<const N: usize>(
    id: &str,
    title: &str,
    method: &str,
    route: &str,
    aliases: [&str; N],
) -> Value {
    json!({
        "id": id,
        "title": title,
        "method": method,
        "route": route,
        "riskClass": "read_only",
        "confirmationPolicy": "none",
        "aliases": aliases.as_slice()
    })
}

fn write_command<const N: usize>(
    id: &str,
    title: &str,
    method: &str,
    route: &str,
    risk_class: &str,
    confirmation_policy: &str,
    aliases: [&str; N],
) -> Value {
    json!({
        "id": id,
        "title": title,
        "method": method,
        "route": route,
        "riskClass": risk_class,
        "confirmationPolicy": confirmation_policy,
        "aliases": aliases.as_slice()
    })
}

fn voice_brain_terms() -> Value {
    json!([
        {"term": "JMCP", "means": "Joint Master Control Plane"},
        {"term": "JCP", "means": "JMCP protocol, version 1.0.0"},
        {"term": "JPCM", "means": "JMCP backbone and transport profile"},
        {"term": "Jeryu", "means": "local evidence and repository governance surface"},
        {"term": "Jankurai", "means": "standards memory and local proof surface"},
        {"term": "Jekko", "means": "headless worker and reasoning adapter"},
        {"term": "Jailgun", "means": "bounded ChatGPT capture and agent execution adapter"},
        {"term": "ZYAL", "means": "superworkflow manifest lane"},
        {"term": "MCP", "means": "tool catalog surface; all authority still routes through jmcp-core"}
    ])
}

fn voice_brain_spoken_aliases() -> Value {
    json!({
        "JMCP": ["JPMC", "J M C P", "J P M C", "jay em see pee"],
        "JCP": ["J C P"],
        "JPCM": ["J P C M", "J P C M profile"],
        "Jeryu": ["Jerry you", "Jeri you"],
        "Jankurai": ["Jankurai", "Jank your eye", "Janko rye"],
        "Jekko": ["Jekko", "J echo", "Gecko"],
        "Jailgun": ["Jail gun"],
        "ZYAL": ["Z Y A L", "zy all", "zile"],
        "MCP": ["M C P", "MPC", "MPCs"],
        "jnoccio-router": ["noccio router", "router MCP", "router tools"]
    })
}

fn voice_brain_mcp_tools() -> Value {
    json!([
        {
            "id": "jnoccio-router.tool-build-probe",
            "route": "/microtasks/router.tool-build-probe/submit",
            "riskClass": "durable_state_mutation",
            "confirmationPolicy": "explicit confirmation required before submit"
        },
        {
            "id": "jnoccio-router.open-model-reasoning-survey",
            "route": "/microtasks/router.open-model-reasoning-survey/submit",
            "riskClass": "durable_state_mutation",
            "confirmationPolicy": "explicit confirmation required before submit"
        },
        {
            "id": "mcp.tool-policy",
            "route": "/voice/brain/tool-policy",
            "riskClass": "read_only",
            "confirmationPolicy": "none"
        },
        {
            "id": "mcp.ledgers",
            "route": "/voice/brain/ledgers",
            "riskClass": "read_only",
            "confirmationPolicy": "none"
        }
    ])
}
