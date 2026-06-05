use crate::routes::{bad_request, internal_error};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use jmcp_app::AppState;
use jmcp_domain::{VoiceLexiconEntry, VoiceTurnCorrection, VoiceTurnRequest};
use serde_json::{json, Value};
use uuid::Uuid;

pub(crate) async fn voice_turns(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(json!(state
        .list_voice_turns()
        .map_err(internal_error)?)))
}

pub(crate) async fn submit_voice_turn(
    State(state): State<AppState>,
    Json(request): Json<VoiceTurnRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let turn = state.submit_voice_turn(request).map_err(bad_request)?;
    Ok(Json(json!(turn)))
}

pub(crate) async fn voice_turn(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let turn = state
        .voice_turn(id)
        .map_err(internal_error)?
        .ok_or((StatusCode::NOT_FOUND, format!("voice turn not found: {id}")))?;
    Ok(Json(json!(turn)))
}

pub(crate) async fn correct_voice_turn(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(correction): Json<VoiceTurnCorrection>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let turn = state
        .correct_voice_turn(id, correction)
        .map_err(bad_request)?;
    Ok(Json(json!(turn)))
}

pub(crate) async fn voice_lexicon(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(json!(state
        .voice_lexicon()
        .map_err(internal_error)?)))
}

pub(crate) async fn replace_voice_lexicon(
    State(state): State<AppState>,
    Json(entries): Json<Vec<VoiceLexiconEntry>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let entries = state.replace_voice_lexicon(entries).map_err(bad_request)?;
    Ok(Json(json!(entries)))
}

pub(crate) async fn voice_metrics(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    Ok(Json(state.voice_metrics().map_err(internal_error)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use jmcp_store::SqliteStore;
    use serde_json::json;

    fn test_state() -> AppState {
        AppState::new(SqliteStore::in_memory().unwrap())
    }

    #[tokio::test]
    async fn voice_turn_route_records_correction_and_metrics() {
        let state = test_state();
        let Json(turn) = submit_voice_turn(
            State(state.clone()),
            Json(VoiceTurnRequest {
                transcript: "Ask Jeryu about the code route".to_owned(),
                subject: Some("repo:jmcp".to_owned()),
                context: json!({}),
                raw_audio_hash: Some("sha256:voice".to_owned()),
                audio_opt_in: false,
                labels: vec!["route".to_owned()],
            }),
        )
        .await
        .unwrap();
        let id = Uuid::parse_str(turn["id"].as_str().unwrap()).unwrap();
        assert_eq!(turn["rawAudioHash"], Value::Null);
        assert_eq!(turn["route"], "jeryu.codegraph.query");

        let Json(corrected) = correct_voice_turn(
            State(state.clone()),
            Path(id),
            Json(VoiceTurnCorrection {
                corrected_transcript: "Ask Jeryu about the code route.".to_owned(),
                labels: vec!["corrected".to_owned()],
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            corrected["correctedTranscript"],
            "Ask Jeryu about the code route."
        );

        let Json(metrics) = voice_metrics(State(state)).await.unwrap();
        assert_eq!(metrics["turnCount"], 1);
        assert_eq!(metrics["correctionCount"], 1);
        assert_eq!(metrics["rawAudioStoredInRepo"], false);
    }

    #[tokio::test]
    async fn voice_lexicon_route_seeds_project_terms() {
        let Json(entries) = voice_lexicon(State(test_state())).await.unwrap();
        let terms = entries
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entry| entry["term"].as_str())
            .collect::<Vec<_>>();
        assert!(terms.contains(&"Jankurai"));
        assert!(terms.contains(&"Jeryu"));
        assert!(terms.contains(&"ZYAL"));
    }
}
