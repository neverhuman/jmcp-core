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

fn set_capability_policy(
    state: &AppState,
    id: &str,
    risk_tier: RiskTier,
    side_effects: SideEffectClass,
) {
    let mut card = state
        .list_capabilities()
        .unwrap()
        .into_iter()
        .find(|card| card.id == id)
        .unwrap_or_else(|| panic!("{id} capability"));
    card.risk_tier = risk_tier;
    card.side_effects = side_effects;
    card.escalation = EscalationRequirement::for_risk(risk_tier);
    state.record_capability_card(card).unwrap();
}

async fn approve_tool_call(
    app: axum::Router,
    capability_id: &str,
    input: Value,
    idempotency_key: &str,
) -> String {
    let (status, approval_work_order) = post(
        app.clone(),
        &format!("/tools/{capability_id}/approval-request"),
        json!({
            "input": input,
            "idempotencyKey": idempotency_key
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let approval_work_order_id = approval_work_order["id"].as_str().unwrap().to_owned();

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
        app,
        "/approvals/approve",
        json!({
            "token": token,
            "approver": "local"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(decision["work_order"]["status"], "Approved");
    approval_work_order_id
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
    set_capability_policy(
        &state,
        "jmcp.plan.create",
        RiskTier::R4,
        SideEffectClass::ExternalMutation,
    );
    let app = router(state);
    let input = json!({
        "title": "",
        "objective": "Router approval proof",
        "steps": []
    });

    let approval_work_order_id = approve_tool_call(
        app.clone(),
        "jmcp.plan.create",
        input.clone(),
        "approval-bound-plan",
    )
    .await;

    let (status, completed) = post(
        app.clone(),
        "/tools/jmcp.plan.create/call",
        json!({
            "input": input,
            "idempotencyKey": "approval-bound-plan",
            "approvalWorkOrderId": approval_work_order_id.clone()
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
            "approvalWorkOrderId": approval_work_order_id.clone()
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(denied_reuse["status"], "denied");
    assert_eq!(denied_reuse["diagnosticClass"], "approval_not_approved");
}

#[tokio::test]
async fn approved_tool_call_denies_input_and_capability_binding_mismatch() {
    let state = state();
    set_capability_policy(
        &state,
        "jmcp.plan.create",
        RiskTier::R4,
        SideEffectClass::ExternalMutation,
    );
    let app = router(state);
    let approved_input = json!({
        "title": "",
        "objective": "Approval binding source",
        "steps": []
    });
    let approval_work_order_id = approve_tool_call(
        app.clone(),
        "jmcp.plan.create",
        approved_input,
        "binding-key",
    )
    .await;

    let (status, input_mismatch) = post(
        app.clone(),
        "/tools/jmcp.plan.create/call",
        json!({
            "input": {
                "title": "",
                "objective": "Different objective must not inherit approval",
                "steps": []
            },
            "idempotencyKey": "binding-key",
            "approvalWorkOrderId": approval_work_order_id.clone()
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(input_mismatch["status"], "denied");
    assert_eq!(
        input_mismatch["diagnosticClass"],
        "approval_binding_mismatch"
    );

    let (status, capability_mismatch) = post(
        app,
        "/tools/zyal.run/call",
        json!({
            "input": { "manifest": {} },
            "idempotencyKey": "binding-key",
            "approvalWorkOrderId": approval_work_order_id
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(capability_mismatch["status"], "denied");
    assert_eq!(
        capability_mismatch["diagnosticClass"],
        "approval_binding_mismatch"
    );
}

#[tokio::test]
async fn r5_tool_call_is_manual_only_for_approval_request_and_invoke() {
    let state = state();
    set_capability_policy(
        &state,
        "jmcp.plan.create",
        RiskTier::R5,
        SideEffectClass::PrivilegedMutation,
    );
    let app = router(state);
    let input = json!({
        "title": "",
        "objective": "R5 manual-only proof",
        "steps": []
    });

    let (status, approval_request) = post(
        app.clone(),
        "/tools/jmcp.plan.create/approval-request",
        json!({ "input": input }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(approval_request
        .as_str()
        .unwrap()
        .contains("R5 capabilities are manual-only"));

    let (status, denied) = post(
        app,
        "/tools/jmcp.plan.create/call",
        json!({
            "input": input,
            "idempotencyKey": "r5-manual-only"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(denied["status"], "denied");
    assert_eq!(denied["diagnosticClass"], "manual_only");
}
