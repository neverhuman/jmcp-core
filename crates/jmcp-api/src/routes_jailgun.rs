use axum::{extract::State, http::StatusCode, Json};
use chrono::Utc;
use jmcp_app::AppState;
use jmcp_domain::{
    JailgunAccountStatusSummary, JailgunAuthSummary, JailgunRegistration, JailgunRunStateSnapshot,
};
use serde::Deserialize;
use serde_json::{json, Value};

const JAILGUN_TOKEN_HEADER: &str = "x-jailgun-token";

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
    let endpoint = request
        .endpoint
        .or(request.url)
        .ok_or_else(|| bad_request("url is required"))?;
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

async fn probe_jailgun(
    endpoint: &str,
    token: &str,
    allowed_url_patterns: Vec<String>,
) -> anyhow::Result<JailgunRegistration> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let mut last_error = None;
    let mcp_reachable = match call_mcp(&client, endpoint, token, "initialize", json!({})).await {
        Ok(_) => true,
        Err(error) => {
            last_error = Some(error.to_string());
            false
        }
    };
    if mcp_reachable {
        call_mcp(&client, endpoint, token, "tools/list", json!({})).await?;
    }
    let auth_summary = fetch_auth_summary(&client, endpoint, token).await?;
    let run_state = fetch_run_state(&client, endpoint, token).await?;
    let now = Utc::now();
    Ok(JailgunRegistration {
        id: JailgunRegistration::record_id(),
        endpoint: endpoint.to_owned(),
        allowed_url_patterns,
        token_present: true,
        mcp_reachable,
        auth_summary,
        run_state,
        last_checked_at: now,
        last_error,
        updated_at: now,
    })
}

async fn call_mcp(
    client: &reqwest::Client,
    endpoint: &str,
    token: &str,
    method: &str,
    params: Value,
) -> anyhow::Result<Value> {
    let response = client
        .post(format!("{}/mcp", endpoint.trim_end_matches('/')))
        .header(JAILGUN_TOKEN_HEADER, token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params,
        }))
        .send()
        .await?;
    let status = response.status();
    let value: Value = response.json().await?;
    if !status.is_success() {
        anyhow::bail!("Jailgun MCP {method} returned {status}");
    }
    if value.get("error").is_some() {
        anyhow::bail!("Jailgun MCP {method} returned an error");
    }
    Ok(value)
}

async fn fetch_auth_summary(
    client: &reqwest::Client,
    endpoint: &str,
    token: &str,
) -> anyhow::Result<JailgunAuthSummary> {
    let response = client
        .get(format!(
            "{}/api/browser/accounts",
            endpoint.trim_end_matches('/')
        ))
        .header(JAILGUN_TOKEN_HEADER, token)
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        anyhow::bail!("Jailgun browser accounts returned {status}");
    }
    let value: Value = response.json().await?;
    let accounts = value
        .get("accounts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|account| {
            Some(JailgunAccountStatusSummary {
                id: account.get("id")?.as_str()?.to_owned(),
                status: account.get("status")?.as_str()?.to_owned(),
                max_tabs: account
                    .get("max_tabs")
                    .and_then(Value::as_u64)
                    .and_then(|tabs| u16::try_from(tabs).ok()),
            })
        })
        .collect();
    Ok(JailgunAuthSummary { accounts })
}

async fn fetch_run_state(
    client: &reqwest::Client,
    endpoint: &str,
    token: &str,
) -> anyhow::Result<JailgunRunStateSnapshot> {
    let response = client
        .get(format!("{}/api/runs", endpoint.trim_end_matches('/')))
        .header(JAILGUN_TOKEN_HEADER, token)
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        anyhow::bail!("Jailgun runs returned {status}");
    }
    let runs: Value = response.json().await?;
    let Some(runs) = runs.as_array() else {
        anyhow::bail!("Jailgun runs response was not an array");
    };
    let running = runs
        .iter()
        .filter(|run| run.get("status").and_then(Value::as_str) == Some("running"))
        .count();
    let latest_run_id = runs
        .first()
        .and_then(|run| run.get("run_id"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(JailgunRunStateSnapshot {
        running,
        latest_run_id,
        degraded_mode: false,
        summary_source: "mcp".to_owned(),
    })
}

fn normalized_jailgun_url(url: &str) -> anyhow::Result<String> {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        anyhow::bail!("url is required");
    }
    let parsed = reqwest::Url::parse(trimmed)?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => anyhow::bail!("Jailgun URL must use http or https"),
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        anyhow::bail!("Jailgun URL must not include credentials");
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        anyhow::bail!("Jailgun URL must not include query or fragment");
    }
    Ok(trimmed.to_owned())
}

fn validate_policy(endpoint: &str, allowed_url_patterns: &[String]) -> anyhow::Result<()> {
    if allowed_url_patterns.is_empty() {
        anyhow::bail!("at least one allowedUrl pattern is required");
    }
    let endpoint = endpoint.trim_end_matches('/');
    let allowed = allowed_url_patterns
        .iter()
        .map(|pattern| pattern.trim().trim_end_matches('/'))
        .any(|pattern| pattern == endpoint);
    if !allowed {
        anyhow::bail!("Jailgun endpoint is outside the provided allowlist");
    }
    Ok(())
}

fn redacted_shell_exports(endpoint: &str, allowed_url_patterns: &[String]) -> Vec<String> {
    vec![
        format!("export JMCP_JAILGUN_URL={}", shell_quote(endpoint)),
        format!(
            "export JMCP_JAILGUN_ALLOWED_URLS={}",
            shell_quote(&allowed_url_patterns.join(","))
        ),
        "export JMCP_JAILGUN_TOKEN=<set-token-in-shell>".to_owned(),
    ]
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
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
