pub(super) fn normalized_jailgun_url(url: &str) -> anyhow::Result<String> {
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

pub(super) fn validate_policy(
    endpoint: &str,
    allowed_url_patterns: &[String],
) -> anyhow::Result<()> {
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

pub(super) fn redacted_shell_exports(
    endpoint: &str,
    allowed_url_patterns: &[String],
) -> Vec<String> {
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
