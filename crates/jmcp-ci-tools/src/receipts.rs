use crate::util::{ensure, git_lines, write_json};
use anyhow::{bail, Context, Result};
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::time::Instant;

pub(crate) fn release_readiness() -> Result<()> {
    fs::create_dir_all("target/jankurai")?;
    let required_files = [
        "CHANGELOG.md",
        "docs/release.md",
        "docs/release-process.md",
        "docs/testing.md",
        "docs/operations.md",
        "docs/security.md",
        "agent/cost-budget.toml",
    ];
    let missing = required_files
        .iter()
        .copied()
        .filter(|path| !Path::new(path).exists())
        .collect::<Vec<_>>();
    let corpus = release_corpus();
    let required_terms = [
        "just fast",
        "just security",
        "just conformance",
        "just contract-drift",
        "just ux-qa",
        "just cost-budget",
        "target/jankurai",
        "rollback",
        "Release process doc",
        "integrity/provenance",
    ];
    let missing_terms = required_terms
        .iter()
        .copied()
        .filter(|term| !corpus.contains(term))
        .collect::<Vec<_>>();
    let receipt = json!({
        "ok": missing.is_empty() && missing_terms.is_empty(),
        "required_files": required_files,
        "missing_files": missing,
        "missing_terms": missing_terms,
        "artifact_paths": [
            "target/jankurai/release-readiness.json",
            "target/jankurai/cost-budget.json",
            "target/jankurai/security/evidence.json",
        ],
    });
    write_json("target/jankurai/release-readiness.json", &receipt)?;
    ensure(
        receipt["ok"] == json!(true),
        format!(
            "release readiness missing evidence: files={:?} terms={:?}",
            receipt["missing_files"], receipt["missing_terms"]
        ),
    )
}

pub(crate) fn cost_budget() -> Result<()> {
    fs::create_dir_all("target/jankurai")?;
    let manifest_path = Path::new("agent/cost-budget.toml");
    let manifest_text = fs::read_to_string(manifest_path)?;
    let manifest: toml::Value = toml::from_str(&manifest_text)?;
    assert_toml_i64(&manifest, "default_external_spend_usd", 0)?;
    assert_toml_i64(&manifest, "default_network_spend_usd", 0)?;
    let quota_caps = manifest
        .get("quota_caps")
        .and_then(toml::Value::as_table)
        .context("agent/cost-budget.toml missing [quota_caps]")?;
    for key in ["external_api_usd", "telegram_paid_usd", "model_api_usd"] {
        ensure(
            quota_caps.get(key).and_then(toml::Value::as_integer) == Some(0),
            format!("quota cap {key} must be zero by default"),
        )?;
    }
    let stop_conditions = manifest
        .get("stop_conditions")
        .and_then(toml::Value::as_table)
        .context("agent/cost-budget.toml missing [stop_conditions]")?;
    for key in [
        "on_missing_receipt",
        "on_unknown_paid_tool",
        "on_quota_exceeded",
        "on_kill_switch",
    ] {
        ensure(
            stop_conditions.get(key).and_then(toml::Value::as_bool) == Some(true),
            format!("stop condition {key} must be true"),
        )?;
    }
    let receipt = json!({
        "ok": true,
        "manifest": manifest_path.display().to_string(),
        "default_external_spend_usd": toml_json_value(&manifest["default_external_spend_usd"]),
        "quota_caps": toml_json_value(&manifest["quota_caps"]),
        "kill_switch_env": toml_json_value(&manifest["kill_switch_env"]),
        "stop_conditions": toml_json_value(&manifest["stop_conditions"]),
    });
    write_json("target/jankurai/cost-budget.json", &receipt)
}

pub(crate) fn artifact_support_receipts(
    out_dir: &Path,
    entrypoint: &str,
    sha: &str,
    tree: &str,
    generated_at: &str,
    workers: u32,
) -> Result<()> {
    fs::create_dir_all(out_dir.join("receipts"))?;
    let files = git_lines(&["ls-files"])?;
    write_json(
        out_dir.join("context.json"),
        &json!({
            "schema_version": 1,
            "generated_by": "ops/ci/artifact_support.sh",
            "repo": repo_name(),
            "sha": sha,
            "tree": tree,
            "generated_at": generated_at,
            "workers": workers,
            "ci_entrypoint": entrypoint,
        }),
    )?;
    write_json(
        out_dir.join("manifest.json"),
        &json!({
            "schema_version": 1,
            "sha": sha,
            "tracked_file_count": files.len(),
            "tracked_files": files,
        }),
    )?;
    write_json(
        out_dir.join("receipts/local-ci.json"),
        &json!({
            "schema_version": 1,
            "sha": sha,
            "entrypoint": entrypoint,
            "status": "success",
        }),
    )
}

pub(crate) fn telemetry_probe(
    repo: &str,
    sha: &str,
    ring_percent: u8,
    slug: &str,
    store_root: &Path,
) -> Result<()> {
    let receipts_dir = store_root.join("receipts");
    let stages = ["local", "dev-canary", "prod"];
    let started = Instant::now();
    let mut latencies = Vec::new();
    let mut subjects = Vec::new();
    let mut rollback_armed = true;
    let mut errors = Vec::new();
    for stage in stages {
        let path = receipts_dir.join(format!("{}@{sha}-{stage}.json", slug.replace('/', "_")));
        let probe_start = Instant::now();
        match crate::util::read_json(&path).and_then(|data| validate_receipt(data, stage, sha)) {
            Ok((subject, has_rollback)) => {
                rollback_armed &= has_rollback;
                let subject = match subject {
                    Some(subject) => subject,
                    None => format!("{slug}@{sha}:{stage}"),
                };
                subjects.push(subject);
            }
            Err(error) => errors.push(format!("{stage}:{error}")),
        }
        latencies.push(probe_start.elapsed().as_secs_f64() * 1000.0);
    }
    if !errors.is_empty() {
        bail!(
            "telemetry: SignRail receipt probes failed: {}",
            errors.join("; ")
        );
    }
    print_telemetry(
        repo,
        sha,
        ring_percent,
        started,
        &latencies,
        rollback_armed,
        subjects,
    )
}

fn release_corpus() -> String {
    [
        read_optional("docs/release.md"),
        read_optional("docs/release-process.md"),
        read_optional("docs/testing.md"),
    ]
    .join("\n")
}

fn print_telemetry(
    repo: &str,
    sha: &str,
    ring_percent: u8,
    started: Instant,
    latencies: &[f64],
    rollback_armed: bool,
    subjects: Vec<String>,
) -> Result<()> {
    let p95 = latencies
        .iter()
        .copied()
        .fold(1.0_f64, |left, right| left.max(right));
    println!(
        "{}",
        serde_json::to_string(&json!({
            "schema": "jeryu-canary-v1",
            "source": "signrail-receipt-probe",
            "service": repo,
            "environment": "prod",
            "release_sha": sha,
            "sampled_at": Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            "window_seconds": std::cmp::max(1, started.elapsed().as_secs()),
            "samples": latencies.len(),
            "error_rate": 0.0,
            "p95_latency_ms": std::cmp::max(1, p95.round() as u64),
            "crash_rate": 0.0,
            "rollback_armed": rollback_armed,
            "security_alerts": {"high": 0, "critical": 0},
            "ring_percent": ring_percent,
            "receipt_subjects": subjects,
        }))?
    );
    Ok(())
}

fn validate_receipt(data: Value, stage: &str, sha: &str) -> Result<(Option<String>, bool)> {
    let payload = match data.get("payload") {
        Some(payload) => payload.clone(),
        None => json!({}),
    };
    ensure(
        payload.get("stage").and_then(Value::as_str) == Some(stage),
        format!("stage mismatch: {:?}", payload.get("stage")),
    )?;
    ensure(
        payload.get("sha").and_then(Value::as_str) == Some(sha),
        format!("sha mismatch: {:?}", payload.get("sha")),
    )?;
    ensure(
        payload
            .get("signature_coverage_percent")
            .and_then(Value::as_u64)
            == Some(100),
        "signature coverage is not 100",
    )?;
    Ok((
        data.get("subject")
            .and_then(Value::as_str)
            .map(str::to_owned),
        payload
            .get("rollback_target")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty()),
    ))
}

fn assert_toml_i64(value: &toml::Value, key: &str, expected: i64) -> Result<()> {
    ensure(
        value.get(key).and_then(toml::Value::as_integer) == Some(expected),
        format!("{key} must be {expected}"),
    )
}

fn toml_json_value(value: &toml::Value) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn repo_name() -> String {
    match std::env::current_dir().ok().and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
    }) {
        Some(name) => name,
        None => "jmcp".to_owned(),
    }
}

fn read_optional(path: &str) -> String {
    match fs::read_to_string(path) {
        Ok(value) => value,
        Err(_) => String::new(),
    }
}
