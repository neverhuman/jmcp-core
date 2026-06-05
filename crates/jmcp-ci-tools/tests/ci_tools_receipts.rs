use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_jmcp-ci-tools")
}

fn temp_dir(name: &str) -> PathBuf {
    let id = NEXT_TEMP.fetch_add(1, Ordering::SeqCst);
    let path =
        std::env::temp_dir().join(format!("jmcp-ci-tools-{name}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn write(path: impl AsRef<Path>, body: &str) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn write_json(path: impl AsRef<Path>, value: Value) {
    write(
        path,
        &(serde_json::to_string_pretty(&value).unwrap() + "\n"),
    );
}

fn read_json(path: impl AsRef<Path>) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn validate_json_accepts_valid_files_and_rejects_invalid_json() {
    let dir = temp_dir("validate-json");
    write(dir.join("valid.json"), r#"{"ok":true}"#);
    write(dir.join("invalid.json"), r#"{"ok":"unterminated}"#);

    assert!(run(&dir, &["validate-json", "valid.json"]).status.success());
    let output = run(&dir, &["validate-json", "invalid.json"]);

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("parse JSON invalid.json"));
}

#[test]
fn contract_drift_reports_generated_contract_mismatch() {
    let dir = temp_dir("contract-drift");
    let required = json!([
        "jcp_version",
        "kind",
        "message_id",
        "message_type",
        "producer",
        "subject",
        "time",
        "trace",
        "authority",
        "policy",
        "data",
        "payload_hash",
        "payload",
        "signature",
    ]);
    let canonical = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Canonical",
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": {
            "jcp_version": { "const": "1.0.0" },
            "kind": { "const": "JCPEnvelope" }
        }
    });
    write_json(
        dir.join("schemas/jcp/1.0.0/jcp.schema.json"),
        canonical.clone(),
    );
    write_json(
        dir.join("tips/v6/JCP_1_0_0_Protocol.schema.json"),
        canonical.clone(),
    );
    write_json(
        dir.join("contracts/events/jcp-envelope.schema.json"),
        canonical,
    );

    let output = run(&dir, &["contract-drift"]);

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("generated event contract drifted"));
}

#[test]
fn jankurai_summary_and_ratchet_accept_non_regression_and_reject_regression() {
    let dir = temp_dir("jankurai");
    write_json(
        dir.join("report.json"),
        json!({
            "score": {"final": 96},
            "raw_score": 96,
            "caps_applied": [],
            "findings": [
                {"rule": "HLT-001"},
                {"rule_id": "HLT-001"},
                {"rule": "HLT-002"}
            ]
        }),
    );

    let summary = run(&dir, &["jankurai-summary", "report.json", "summary.json"]);
    assert!(summary.status.success());
    let summary = read_json(dir.join("summary.json"));
    assert_eq!(summary["score"], 96.0);
    assert_eq!(summary["rule_counts"]["HLT-001"], 2);
    assert_eq!(summary["rule_counts"]["HLT-002"], 1);

    write_json(
        dir.join("baseline.json"),
        json!({"score": 90, "caps_applied": [], "rule_counts": {"HLT-001": 2, "HLT-002": 1}}),
    );
    assert!(
        run(&dir, &["jankurai-ratchet", "baseline.json", "summary.json"])
            .status
            .success()
    );

    write_json(
        dir.join("regressing.json"),
        json!({"score": 80, "caps_applied": [], "findings": []}),
    );
    let regression = run(
        &dir,
        &["jankurai-ratchet", "summary.json", "regressing.json"],
    );
    assert!(!regression.status.success());
    assert!(String::from_utf8_lossy(&regression.stderr).contains("REGRESSION"));
}

#[test]
fn release_and_cost_budget_receipts_validate_local_policy() {
    let dir = temp_dir("release-cost");
    write(dir.join("CHANGELOG.md"), "# Changelog\n");
    write(
        dir.join("docs/release.md"),
        "Release process doc\nrollback\nintegrity/provenance\ntarget/jankurai\njust fast\njust security\njust conformance\njust contract-drift\njust ux-qa\njust cost-budget\n",
    );
    write(
        dir.join("docs/release-process.md"),
        "Run just fast and keep target/jankurai receipts for rollback.\n",
    );
    write(
        dir.join("docs/testing.md"),
        "Proofs include just security, just conformance, just contract-drift, just ux-qa, and just cost-budget.\n",
    );
    write(dir.join("docs/operations.md"), "target/jankurai rollback\n");
    write(dir.join("docs/security.md"), "just security\n");
    write(
        dir.join("agent/cost-budget.toml"),
        r#"default_external_spend_usd = 0
default_network_spend_usd = 0
kill_switch_env = "JMCP_COST_KILL_SWITCH"

[quota_caps]
external_api_usd = 0
telegram_paid_usd = 0
model_api_usd = 0

[stop_conditions]
on_missing_receipt = true
on_unknown_paid_tool = true
on_quota_exceeded = true
on_kill_switch = true
"#,
    );

    assert!(run(&dir, &["release-readiness"]).status.success());
    assert!(run(&dir, &["cost-budget"]).status.success());
    assert_eq!(
        read_json(dir.join("target/jankurai/release-readiness.json"))["ok"],
        true
    );
    assert_eq!(
        read_json(dir.join("target/jankurai/cost-budget.json"))["default_external_spend_usd"],
        0
    );
}

#[test]
fn artifact_support_receipts_write_context_manifest_and_local_ci_receipt() {
    let dir = temp_dir("artifact-support");
    git(&dir, &["init"]);
    write(dir.join("tracked.txt"), "tracked\n");
    git(&dir, &["add", "tracked.txt"]);

    let output = run(
        &dir,
        &[
            "artifact-support-receipts",
            "--out-dir",
            "target/artifacts",
            "--entrypoint",
            "just check",
            "--sha",
            "abc123",
            "--tree",
            "def456",
            "--generated-at",
            "2026-06-04T00:00:00Z",
            "--workers",
            "40",
        ],
    );

    assert!(output.status.success());
    assert_eq!(
        read_json(dir.join("target/artifacts/context.json"))["ci_entrypoint"],
        "just check"
    );
    assert_eq!(
        read_json(dir.join("target/artifacts/manifest.json"))["tracked_file_count"],
        1
    );
    assert_eq!(
        read_json(dir.join("target/artifacts/receipts/local-ci.json"))["status"],
        "success"
    );
}

#[test]
fn telemetry_probe_validates_all_stage_receipts_and_reports_json() {
    let dir = temp_dir("telemetry");
    let receipts = dir.join("store/receipts");
    for stage in ["local", "dev-canary", "prod"] {
        write_json(
            receipts.join(format!("jmcp_test@abc123-{stage}.json")),
            json!({
                "subject": format!("jmcp/test@abc123:{stage}"),
                "payload": {
                    "stage": stage,
                    "sha": "abc123",
                    "signature_coverage_percent": 100,
                    "rollback_target": "previous"
                }
            }),
        );
    }

    let output = run(
        &dir,
        &[
            "telemetry-probe",
            "--repo",
            "jmcp",
            "--sha",
            "abc123",
            "--ring-percent",
            "5",
            "--slug",
            "jmcp/test",
            "--store-root",
            "store",
        ],
    );

    assert!(output.status.success());
    let telemetry: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(telemetry["source"], "signrail-receipt-probe");
    assert_eq!(telemetry["rollback_armed"], true);
    assert_eq!(telemetry["samples"], 3);
}

#[test]
fn telemetry_probe_rejects_stage_or_sha_mismatch() {
    let dir = temp_dir("telemetry-failure");
    let receipts = dir.join("store/receipts");
    for stage in ["local", "dev-canary", "prod"] {
        write_json(
            receipts.join(format!("jmcp@abc123-{stage}.json")),
            json!({
                "payload": {
                    "stage": if stage == "prod" { "local" } else { stage },
                    "sha": "abc123",
                    "signature_coverage_percent": 100,
                    "rollback_target": "previous"
                }
            }),
        );
    }

    let output = run(
        &dir,
        &[
            "telemetry-probe",
            "--repo",
            "jmcp",
            "--sha",
            "abc123",
            "--ring-percent",
            "5",
            "--slug",
            "jmcp",
            "--store-root",
            "store",
        ],
    );

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("stage mismatch"));
}

#[test]
fn mock_coverage_writes_generic_summary_receipt() {
    let dir = temp_dir("mock-coverage");
    write(
        dir.join("agent/coverage-sources.toml"),
        r#"version = 1

[[source]]
id = "jmcp-mock-coverage"
kind = "jankurai_artifact"
format = "generic-json-summary"
mode = "required"
artifacts = ["target/jankurai/coverage/mock-coverage.json"]
"#,
    );

    let output = run(
        &dir,
        &[
            "mock-coverage",
            "--config",
            "agent/coverage-sources.toml",
            "--out",
            "target/jankurai/coverage/mock-coverage.json",
        ],
    );

    assert!(output.status.success());
    let receipt = read_json(dir.join("target/jankurai/coverage/mock-coverage.json"));
    assert_eq!(receipt["status"], "pass");
    assert_eq!(receipt["metrics"]["uses_live_services"], false);
    assert_eq!(receipt["findings"].as_array().unwrap().len(), 0);
    assert!(receipt["live_testing_exclusions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item.as_str().unwrap().contains("Telegram")));
}
