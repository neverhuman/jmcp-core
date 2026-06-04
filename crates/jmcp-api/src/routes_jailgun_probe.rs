use chrono::Utc;
use jmcp_domain::{
    JailgunAccountStatusSummary, JailgunAuthSummary, JailgunRegistration, JailgunRunStateSnapshot,
};
use serde_json::{json, Value};

const JAILGUN_TOKEN_HEADER: &str = "x-jailgun-token";

pub(super) async fn probe_jailgun(
    endpoint: &str,
    token: &str,
    allowed_url_patterns: Vec<String>,
) -> anyhow::Result<JailgunRegistration> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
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
