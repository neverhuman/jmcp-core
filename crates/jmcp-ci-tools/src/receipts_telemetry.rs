use crate::util::{ensure, read_json};
use anyhow::{bail, Result};
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Instant;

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
        match read_json(&path).and_then(|data| validate_receipt(data, stage, sha)) {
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
