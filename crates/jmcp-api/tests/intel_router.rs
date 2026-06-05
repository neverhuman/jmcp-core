use axum::{
    body::{to_bytes, Body},
    http::{Method, Request, StatusCode},
};
use jmcp_api::router;
use jmcp_app::AppState;
use jmcp_store::SqliteStore;
use serde_json::{json, Value};
use tower::ServiceExt;

fn state() -> AppState {
    AppState::new(SqliteStore::in_memory().unwrap())
}

async fn request(method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let app = router(state());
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

#[tokio::test]
async fn catalog_lists_registered_subjects() {
    let (status, body) = request(Method::GET, "/intel/catalog", None).await;
    assert_eq!(status, StatusCode::OK);
    let domains: Vec<String> = body
        .as_array()
        .expect("catalog is an array")
        .iter()
        .filter_map(|d| d.get("domain").and_then(Value::as_str).map(str::to_owned))
        .collect();
    for expected in ["repos", "agents", "jekko-runs", "ci-bottlenecks", "tool-gaps"] {
        assert!(domains.contains(&expected.to_owned()), "missing subject {expected} in {domains:?}");
    }
}

#[tokio::test]
async fn digest_has_snapshot_shape() {
    let (status, body) = request(Method::GET, "/intel/digest", None).await;
    assert_eq!(status, StatusCode::OK);
    for key in ["generation", "capturedAt", "domains", "catalog", "topPriorities", "degraded"] {
        assert!(body.get(key).is_some(), "digest missing `{key}`: {body}");
    }
}

#[tokio::test]
async fn agents_subject_is_empty_on_fresh_store() {
    // A fresh in-memory store has no agent sessions, so the agents source yields
    // an empty (but well-formed) result — no degraded marker (it is in-process).
    let (status, body) = request(Method::GET, "/intel/agents", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.get("subject").and_then(Value::as_str), Some("agents"));
    assert_eq!(body.get("items").and_then(Value::as_array).map(Vec::len), Some(0));
}

#[tokio::test]
async fn unknown_subject_is_404() {
    let (status, _) = request(Method::GET, "/intel/not-a-real-subject", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn query_post_routes_to_subject() {
    let (status, body) = request(Method::POST, "/intel/query", Some(json!({ "subject": "agents" }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.get("subject").and_then(Value::as_str), Some("agents"));
}
