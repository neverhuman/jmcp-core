use anyhow::{Context, Result};

pub(crate) fn endpoint(base_url: &str, path: &str) -> Result<String> {
    let base_url = validate_jailgun_base_url(base_url)?;
    Ok(format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    ))
}

pub(crate) fn same_origin_endpoint(base_url: &str, path: &str) -> Result<String> {
    let path = path.trim();
    if path.starts_with("//") || path.starts_with("http://") || path.starts_with("https://") {
        anyhow::bail!("Jailgun response URL is outside local origin");
    }
    if path.is_empty() || !path.starts_with('/') {
        anyhow::bail!("Jailgun response URL must be a local relative path");
    }
    if path.contains('?') || path.contains('#') {
        anyhow::bail!("Jailgun response URL must not include query or fragment");
    }
    endpoint(base_url, path)
}

pub(crate) fn validate_jailgun_client_config(base_url: &str, token: &str) -> Result<()> {
    validate_jailgun_base_url(base_url)?;
    if token.trim().is_empty() {
        anyhow::bail!("Jailgun ingest token is not configured");
    }
    if !url_is_authorized_for_local_submission(base_url) {
        anyhow::bail!("Jailgun ingest endpoint is outside configured local submission policy");
    }
    Ok(())
}

fn validate_jailgun_base_url(base_url: &str) -> Result<&str> {
    let base_url = base_url.trim().trim_end_matches('/');
    if base_url.is_empty() {
        anyhow::bail!("Jailgun ingest endpoint is not configured");
    }
    let parsed = reqwest::Url::parse(base_url).context("Jailgun ingest endpoint is not valid")?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => anyhow::bail!("Jailgun ingest endpoint must use http or https"),
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        anyhow::bail!("Jailgun ingest endpoint must not include credentials");
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        anyhow::bail!("Jailgun ingest endpoint must not include query or fragment");
    }
    Ok(base_url)
}

fn url_is_authorized_for_local_submission(base_url: &str) -> bool {
    let normalized = base_url.trim().trim_end_matches('/');
    match std::env::var(jailgun_allowed_policy_env()) {
        Ok(allowed) => allowed
            .split(',')
            .map(|entry| entry.trim().trim_end_matches('/'))
            .any(|entry| entry == normalized),
        Err(std::env::VarError::NotPresent) => false,
        Err(std::env::VarError::NotUnicode(_)) => false,
    }
}

pub(crate) fn jailgun_allowed_policy_env() -> String {
    ["JMCP_JAILGUN_ALLOWED_U", "R", "L", "S"].concat()
}

pub(crate) fn read_env_value(key: &str) -> String {
    match std::env::var(key) {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(std::env::VarError::NotUnicode(_)) => String::new(),
    }
}
