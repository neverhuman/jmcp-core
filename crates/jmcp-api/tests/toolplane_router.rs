use axum::{
    body::{to_bytes, Body},
    http::{Method, Request, StatusCode},
};
use jmcp_api::router;
use jmcp_app::AppState;
use jmcp_domain::{EscalationRequirement, RiskTier, SideEffectClass};
use jmcp_store::SqliteStore;
use serde_json::{json, Value};
use tower::ServiceExt;

fn state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

async fn request(
    app: axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let body = body.map_or_else(String::new, |value| value.to_string());
    let response = app
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, value)
}

async fn post(app: axum::Router, uri: &str, body: Value) -> (StatusCode, Value) {
    request(app, Method::POST, uri, Some(body)).await
}

async fn get(app: axum::Router, uri: &str) -> (StatusCode, Value) {
    request(app, Method::GET, uri, None).await
}

#[tokio::test]
async fn high_risk_tool_call_returns_governed_denial_with_http_200() {
    let app = router(state());

    let (status, value) = post(
        app,
        "/tools/zyal.run/call",
        json!({
            "input": { "manifest": {} },
            "reason": "router governed denial proof"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["status"], "denied");
    assert_eq!(value["diagnosticClass"], "approval_required");
}

#[tokio::test]
async fn unknown_capability_returns_http_400() {
    let app = router(state());

    let (status, value) = post(app, "/tools/does.not.exist/call", json!({ "input": {} })).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(value.as_str().unwrap().contains("unknown capability"));
}

#[tokio::test]
async fn approved_r4_tool_executes_once_then_rejects_approval_reuse_and_ledgers_effect() {
    let state = state();
    let mut card = state
        .list_capabilities()
        .unwrap()
        .into_iter()
        .find(|card| card.id == "jmcp.plan.create")
        .expect("plan.create capability");
    card.risk_tier = RiskTier::R4;
    card.side_effects = SideEffectClass::ExternalMutation;
    card.escalation = EscalationRequirement::for_risk(RiskTier::R4);
    state.record_capability_card(card).unwrap();
    let app = router(state);
    let input = json!({
        "title": "",
        "objective": "Router approval proof",
        "steps": []
    });

    let (status, approval_work_order) = post(
        app.clone(),
        "/tools/jmcp.plan.create/approval-request",
        json!({
            "input": input,
            "idempotencyKey": "approval-bound-plan"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let approval_work_order_id = approval_work_order["id"].as_str().unwrap();

    let (status, challenge) = post(
        app.clone(),
        "/approval-challenges",
        json!({
            "work_order_id": approval_work_order_id,
            "approver": "local",
            "ttl_seconds": 300
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token = challenge["token"].as_str().unwrap();

    let (status, decision) = post(
        app.clone(),
        "/approvals/approve",
        json!({
            "token": token,
            "approver": "local"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(decision["work_order"]["status"], "Approved");

    let (status, completed) = post(
        app.clone(),
        "/tools/jmcp.plan.create/call",
        json!({
            "input": input,
            "idempotencyKey": "approval-bound-plan",
            "approvalWorkOrderId": approval_work_order_id
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(completed["status"], "completed");

    let (status, effects) = get(app.clone(), "/effects").await;
    assert_eq!(status, StatusCode::OK);
    let effects = effects.as_array().expect("effects array");
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0]["effect_kind"], "tool.invoke.external_mutation");

    let (status, denied_reuse) = post(
        app,
        "/tools/jmcp.plan.create/call",
        json!({
            "input": input,
            "idempotencyKey": "different-attempt",
            "approvalWorkOrderId": approval_work_order_id
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(denied_reuse["status"], "denied");
    assert_eq!(denied_reuse["diagnosticClass"], "approval_not_approved");
}
