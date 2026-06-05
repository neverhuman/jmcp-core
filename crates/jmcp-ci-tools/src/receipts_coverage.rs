use crate::util::{ensure, write_json};
use anyhow::{Context, Result};
use serde_json::json;
use std::fs;
use std::path::Path;

pub(crate) fn mock_coverage(config_path: &Path, out_path: &Path) -> Result<()> {
    let config_text = fs::read_to_string(config_path)
        .with_context(|| format!("read {}", config_path.display()))?;
    let config: toml::Value =
        toml::from_str(&config_text).with_context(|| format!("parse {}", config_path.display()))?;
    assert_mock_coverage_source(&config, out_path)?;

    let mock_only_gates = [
        json!({
            "id": "rust-toolplane-route-oneshot",
            "command": "rtk cargo test -p jmcp-api toolplane_router --locked",
            "surfaces": ["approval requests", "approval binding", "effects", "unknown capability"],
            "strategy": "axum oneshot with in-memory SQLite",
        }),
        json!({
            "id": "rust-app-replay-redaction-dispatch",
            "command": "rtk cargo test -p jmcp-app --locked",
            "surfaces": ["effect replay idempotency", "lease reclaim", "recursive redaction"],
            "strategy": "fake runtimes and in-memory SQLite",
        }),
        json!({
            "id": "rust-speechd-routes",
            "command": "rtk cargo test -p jmcp-speechd --locked",
            "surfaces": ["health", "transcribe", "synthesize wav/ogg", "fail closed"],
            "strategy": "local axum oneshot; no audio model process",
        }),
        json!({
            "id": "ci-helper-receipts",
            "command": "rtk cargo test -p jmcp-ci-tools --locked",
            "surfaces": ["JSON validation", "contract drift", "release/cost receipts", "Jankurai summaries", "artifact support", "telemetry probes"],
            "strategy": "standard-library scratch dirs and local fixture files",
        }),
        json!({
            "id": "cockpit-runtime-mocks",
            "command": "rtk npm --workspace @jmcp/cockpit run test",
            "surfaces": ["runtime refresh", "partial backend degradation", "fixture-backed recovery", "approval/replay/evidence rendering", "EventSource refresh"],
            "strategy": "mocked fetch and EventSource",
        }),
        json!({
            "id": "web-ux-route-mocks",
            "command": "rtk npm --prefix apps/web run test:ux",
            "surfaces": ["desktop Chromium", "mobile Chromium", "mocked live cockpit states", "ARIA snapshots", "screenshots", "Axe", "geometry receipts"],
            "strategy": "Playwright route mocks and init-script EventSource",
        }),
    ];
    let live_testing_exclusions = [
        "Telegram Bot API polling, webhooks, file downloads, and live approvals",
        "Jeryu hosted/local service calls outside committed deterministic fixtures",
        "Jekko daemon, jnoccio router, and fusion endpoints",
        "Jailgun run submission, review-packet fetch, and remote ingest",
        "Paid model APIs, hosted browser/account flows, and metered cloud services",
    ];
    let artifact_paths = [
        out_path.display().to_string(),
        "target/jankurai/coverage/coverage-audit.json".to_owned(),
        "target/jankurai/coverage/coverage-audit.md".to_owned(),
        "target/jankurai/ux-qa/".to_owned(),
        "target/jankurai/ux-qa/geometry.json".to_owned(),
    ];
    let mock_only_gate_count = mock_only_gates.len();
    let live_testing_exclusion_count = live_testing_exclusions.len();
    let artifact_path_count = artifact_paths.len();

    let receipt = json!({
        "status": "pass",
        "generated_by": "jmcp-ci-tools mock-coverage",
        "config_path": config_path.display().to_string(),
        "artifact_paths": artifact_paths,
        "mock_only_gates": mock_only_gates,
        "live_testing_exclusions": live_testing_exclusions,
        "metrics": {
            "mock_only_gate_count": mock_only_gate_count,
            "live_testing_exclusion_count": live_testing_exclusion_count,
            "artifact_path_count": artifact_path_count,
            "external_spend_usd": 0,
            "uses_live_services": false,
        },
        "findings": [],
    });
    write_json(out_path, &receipt)
}

fn assert_mock_coverage_source(config: &toml::Value, out_path: &Path) -> Result<()> {
    ensure(
        config.get("version").and_then(toml::Value::as_integer) == Some(1),
        "coverage sources version must be 1",
    )?;
    let sources = config
        .get("source")
        .and_then(toml::Value::as_array)
        .context("coverage sources must declare [[source]] entries")?;
    let source = sources
        .iter()
        .find(|source| source.get("id").and_then(toml::Value::as_str) == Some("jmcp-mock-coverage"))
        .context("coverage sources must include source id jmcp-mock-coverage")?;
    ensure(
        source.get("format").and_then(toml::Value::as_str) == Some("generic-json-summary"),
        "jmcp-mock-coverage must use generic-json-summary",
    )?;
    ensure(
        source.get("mode").and_then(toml::Value::as_str) == Some("required"),
        "jmcp-mock-coverage must be required",
    )?;
    let configured_artifacts = source
        .get("artifacts")
        .and_then(toml::Value::as_array)
        .context("jmcp-mock-coverage must declare artifacts")?;
    let out = out_path.display().to_string();
    ensure(
        configured_artifacts
            .iter()
            .filter_map(toml::Value::as_str)
            .any(|artifact| artifact == out),
        format!("jmcp-mock-coverage artifacts must include {out}"),
    )
}
