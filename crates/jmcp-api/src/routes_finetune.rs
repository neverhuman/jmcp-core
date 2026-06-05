use crate::routes::{bad_request, internal_error};
use axum::{extract::State, http::StatusCode, Json};
use jmcp_app::AppState;
use jmcp_domain::{FineTuneAdapterKind, FineTuneCandidate};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DatasetExportRequest {
    adapter_kind: FineTuneAdapterKind,
    benchmark_minutes: Option<f32>,
    export_uri: Option<String>,
}

pub(crate) async fn fine_tune_candidates(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(json!(state
        .list_fine_tune_candidates()
        .map_err(internal_error)?)))
}

pub(crate) async fn record_fine_tune_candidate(
    State(state): State<AppState>,
    Json(candidate): Json<FineTuneCandidate>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let candidate = state
        .record_fine_tune_candidate(&candidate)
        .map_err(bad_request)?;
    Ok(Json(json!(candidate)))
}

pub(crate) async fn export_dataset_manifest(
    State(state): State<AppState>,
    Json(request): Json<DatasetExportRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let manifest = state
        .export_dataset_manifest(
            request.adapter_kind,
            request.benchmark_minutes,
            request.export_uri,
        )
        .map_err(bad_request)?;
    Ok(Json(json!(manifest)))
}

pub(crate) async fn fine_tune_kpis(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(state.fine_tune_kpis().map_err(internal_error)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use chrono::Utc;
    use jmcp_store::SqliteStore;
    use serde_json::json;
    use uuid::Uuid;

    fn test_state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[tokio::test]
    async fn finetune_export_counts_only_consented_candidates() {
        let state = test_state();
        for consent in [true, false, true] {
            let candidate = FineTuneCandidate {
                id: Uuid::new_v4(),
                source_turn_id: None,
                adapter_kind: FineTuneAdapterKind::ReasonerRouting,
                input: json!({ "utterance": "status" }),
                output: json!({ "route": "jmcp.capabilities.refresh" }),
                labels: vec!["route".to_owned()],
                consent,
                created_at: Utc::now(),
            };
            let _ = record_fine_tune_candidate(State(state.clone()), Json(candidate))
                .await
                .unwrap();
        }

        let Json(manifest) = export_dataset_manifest(
            State(state.clone()),
            Json(DatasetExportRequest {
                adapter_kind: FineTuneAdapterKind::ReasonerRouting,
                benchmark_minutes: Some(20.0),
                export_uri: Some("$XDG_DATA_HOME/jmcp/finetune/reasoner.jsonl".to_owned()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(manifest["splitStrategy"], "recording_session");
        assert_eq!(
            manifest["trainCount"].as_u64().unwrap()
                + manifest["devCount"].as_u64().unwrap()
                + manifest["testCount"].as_u64().unwrap(),
            2
        );

        let Json(kpis) = fine_tune_kpis(State(state)).await.unwrap();
        assert_eq!(kpis["candidateCount"], 3);
        assert_eq!(kpis["consentedCandidateCount"], 2);
        assert_eq!(kpis["rawAudioRepoPathAllowed"], false);
    }
}
