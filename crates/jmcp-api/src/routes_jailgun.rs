use axum::{extract::State, http::StatusCode, Json};
use jmcp_app::AppState;
use jmcp_domain::JailgunRegistration;
use serde::Deserialize;
use serde_json::{json, Value};

#[path = "routes_jailgun_policy.rs"]
mod policy;
#[path = "routes_jailgun_probe.rs"]
mod probe;

use policy::{normalized_jailgun_url, redacted_shell_exports, validate_policy};
use probe::probe_jailgun;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct JailgunSetupRequest {
    pub url: Option<String>,
    pub endpoint: Option<String>,
    pub token: String,
    pub allowed_urls: Vec<String>,
    pub allowed_url_patterns: Vec<String>,
}

pub(crate) async fn jailgun_status(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let registration = state
        .jailgun_registration()
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok(Json(match registration {
        Some(registration) => json!(registration),
        None => json!({
            "id": JailgunRegistration::record_id(),
            "endpoint": null,
            "allowedUrlPatterns": [],
            "tokenPresent": false,
            "mcpReachable": false,
            "authSummary": { "accounts": [] },
            "runState": {
                "running": 0,
                "latestRunId": null,
                "degradedMode": true,
                "summarySource": "unconfigured"
            },
            "lastCheckedAt": null,
            "lastError": "Jailgun is not registered",
            "updatedAt": null
        }),
    }))
}

pub(crate) async fn jailgun_setup(
    State(state): State<AppState>,
    Json(request): Json<JailgunSetupRequest>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let endpoint = match request.endpoint.or(request.url) {
        Some(endpoint) => endpoint,
        None => return Err(bad_request("url is required")),
    };
    let endpoint = normalized_jailgun_url(&endpoint).map_err(bad_request)?;
    if request.token.trim().is_empty() {
        return Err(bad_request("token is required"));
    }
    let allowed_url_patterns = if request.allowed_url_patterns.is_empty() {
        request.allowed_urls
    } else {
        request.allowed_url_patterns
    };
    validate_policy(&endpoint, &allowed_url_patterns).map_err(bad_request)?;

    let registration = probe_jailgun(&endpoint, request.token.trim(), allowed_url_patterns)
        .await
        .map_err(|err| (StatusCode::BAD_GATEWAY, err.to_string()))?;
    state
        .record_jailgun_registration(&registration)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;

    Ok(Json(json!({
        "registration": registration,
        "shellExports": redacted_shell_exports(&endpoint, &registration.allowed_url_patterns),
    })))
}

fn bad_request(message: impl ToString) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use jmcp_store::SqliteStore;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    #[tokio::test]
    async fn setup_validates_jailgun_and_persists_redacted_state() {
        let jailgun = fake_jailgun_server();
        let state = AppState::new(SqliteStore::in_memory().unwrap());

        let Json(value) = jailgun_setup(
            State(state.clone()),
            Json(JailgunSetupRequest {
                url: Some(jailgun.clone()),
                token: "super-secret-token".to_owned(),
                allowed_urls: vec![jailgun.clone()],
                ..Default::default()
            }),
        )
        .await
        .unwrap();

        let encoded = value.to_string();
        assert!(encoded.contains("\"tokenPresent\":true"));
        assert!(!encoded.contains("super-secret-token"));
        assert!(encoded.contains("<set-token-in-shell>"));

        let stored = state
            .jailgun_registration()
            .unwrap()
            .expect("registration persisted");
        assert_eq!(stored.endpoint, jailgun);
        assert!(stored.mcp_reachable);
        assert!(stored.token_present);
        assert_eq!(stored.auth_summary.accounts[0].id, "acct-a");
        assert_eq!(stored.run_state.latest_run_id.as_deref(), Some("run-1"));
    }

    #[tokio::test]
    async fn failed_setup_validation_does_not_persist() {
        let jailgun = fake_jailgun_server();
        let state = AppState::new(SqliteStore::in_memory().unwrap());

        let error = jailgun_setup(
            State(state.clone()),
            Json(JailgunSetupRequest {
                url: Some(jailgun),
                token: "super-secret-token".to_owned(),
                allowed_urls: vec!["http://127.0.0.1:1".to_owned()],
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();

        assert_eq!(error.0, StatusCode::BAD_REQUEST);
        assert!(state.jailgun_registration().unwrap().is_none());
    }

    #[tokio::test]
    async fn status_reports_unconfigured_shape() {
        let state = AppState::new(SqliteStore::in_memory().unwrap());

        let Json(value) = jailgun_status(State(state)).await.unwrap();

        assert_eq!(value["tokenPresent"], false);
        assert_eq!(value["mcpReachable"], false);
        assert_eq!(value["runState"]["degradedMode"], true);
    }

    fn fake_jailgun_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut bytes = [0_u8; 8192];
                let read = stream.read(&mut bytes).unwrap();
                let request = String::from_utf8_lossy(&bytes[..read]);
                assert!(request.contains("x-jailgun-token: super-secret-token"));
                let body = if request.starts_with("POST /mcp ") {
                    r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#.to_owned()
                } else if request.starts_with("GET /api/browser/accounts ") {
                    r#"{"accounts":[{"id":"acct-a","status":"ready","max_tabs":3}]}"#.to_owned()
                } else if request.starts_with("GET /api/runs ") {
                    r#"[{"run_id":"run-1","status":"running"}]"#.to_owned()
                } else {
                    r#"{"error":"unexpected"}"#.to_owned()
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        format!("http://{addr}")
    }
}
