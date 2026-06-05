use crate::util::{ensure, write_json};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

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

fn release_corpus() -> String {
    [
        read_optional("docs/release.md"),
        read_optional("docs/release-process.md"),
        read_optional("docs/testing.md"),
    ]
    .join("\n")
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

fn read_optional(path: &str) -> String {
    match fs::read_to_string(path) {
        Ok(value) => value,
        Err(_) => String::new(),
    }
}
