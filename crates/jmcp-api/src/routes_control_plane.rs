use crate::routes::internal_error;
use axum::{extract::State, Json};
use jmcp_app::AppState;
use serde_json::{json, Value};

pub(crate) async fn control_plane(
    State(state): State<AppState>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    Ok(Json(json!(state
        .control_plane_summary()
        .map_err(internal_error)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmcp_domain::MicrotaskOverrides;
    use jmcp_store::SqliteStore;

    #[tokio::test]
    async fn control_plane_route_reports_policy_and_workcells() {
        let state = AppState::new(SqliteStore::in_memory().unwrap());
        state
            .submit_microtask(
                "jankurai.changed-path-audit",
                MicrotaskOverrides {
                    repo: Some("Jankurai".to_owned()),
                    ..MicrotaskOverrides::default()
                },
            )
            .unwrap();

        let Json(value) = control_plane(State(state)).await.unwrap();

        assert_eq!(value["eventBus"]["appendOnly"], true);
        assert_eq!(value["policy"]["directPersistenceAllowed"], false);
        assert_eq!(value["activeWorkcells"][0]["persistence"], "pr_export_only");
        assert!(value["repos"]
            .as_array()
            .unwrap()
            .iter()
            .any(|repo| repo["name"] == "Jankurai"));
    }
}
