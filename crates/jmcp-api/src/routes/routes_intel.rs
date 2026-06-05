//! `/intel/*` — pre-scored, pre-ranked system intel for the JARVIS voice brain and
//! cockpit. These build a snapshot on demand from the (fast, mostly in-process)
//! sources; a warm `FabricFingertips` snapshot is layered in separately.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use jmcp_app::AppState;
use jmcp_intel::{default_registry, FabricSnapshot, IntelContext, IntelQuery, Lens, Scope};
use serde_json::{json, Value};

fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

/// Current event watermark as the snapshot generation, or `-1` if unavailable.
fn generation(state: &AppState) -> i64 {
    match state.event_watermark() {
        Ok(watermark) => watermark,
        Err(_) => -1,
    }
}

/// `GET /intel/digest` — the whole pre-ranked fingertips snapshot.
pub(crate) async fn intel_digest(State(state): State<AppState>) -> Json<Value> {
    let registry = default_registry();
    let gen = generation(&state);
    let ctx = IntelContext::new(state, now());
    let snapshot = FabricSnapshot::build(&registry, &ctx, gen).await;
    Json(json!(snapshot))
}

/// `GET /intel/catalog` — the subject x lens descriptors.
pub(crate) async fn intel_catalog() -> Json<Value> {
    Json(json!(default_registry().descriptors()))
}

/// `GET /intel/:subject?lens=&scope=&limit=&relevance=`
pub(crate) async fn intel_subject(
    State(state): State<AppState>,
    Path(subject): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let registry = default_registry();
    if registry.get(&subject).is_none() {
        return Err((StatusCode::NOT_FOUND, format!("unknown intel subject: {subject}")));
    }
    let lens = params.get("lens").and_then(|raw| Lens::parse(raw));
    let scope = match params.get("scope") {
        Some(raw) => Scope::parse(raw),
        None => Scope::Global,
    };
    let limit = match params.get("limit").and_then(|raw| raw.parse::<usize>().ok()) {
        Some(value) => value,
        None => 12,
    };
    let query = IntelQuery {
        subject: subject.clone(),
        lens,
        scope: scope.clone(),
        limit,
        relevance: params.get("relevance").cloned(),
    };
    let ctx = IntelContext::new(state, now());
    let items = registry.query(&ctx, &query).await;
    Ok(Json(json!({
        "subject": subject,
        "lens": lens,
        "scope": scope,
        "items": items,
    })))
}

/// `POST /intel/query` — body is an `IntelQuery` (carries an optional `relevance`).
pub(crate) async fn intel_query(
    State(state): State<AppState>,
    Json(query): Json<IntelQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let registry = default_registry();
    if registry.get(&query.subject).is_none() {
        return Err((
            StatusCode::NOT_FOUND,
            format!("unknown intel subject: {}", query.subject),
        ));
    }
    let ctx = IntelContext::new(state, now());
    let items = registry.query(&ctx, &query).await;
    Ok(Json(json!({ "subject": query.subject, "items": items })))
}
