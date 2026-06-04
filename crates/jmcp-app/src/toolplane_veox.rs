use serde_json::{json, Value};
use std::path::Path;

use super::broker::BrokerExecution;
use super::support::evidence;

const VEOX_ROOT: &str = "/home/ubuntu/veox-split";
const VEOX_STATUS_ENTRY_LIMIT: usize = 20;
const VEOX_RESULT_ENTRY_LIMIT: usize = 20;
const VEOX_RESULT_CANDIDATE_DIRS: &[&str] = &[
    ".ci-status",
    "veox-proofs/proof",
    "veox-proofs/target/jankurai",
    "veox-stage-catalog/artifacts",
    "veox-stage-catalog/target/jankurai",
    "veox-enclave/target/jankurai",
    "veox-warp/target/jankurai",
    "veox-deploy/target/jankurai",
];

pub(super) fn execute_veox_status() -> BrokerExecution {
    let root = Path::new(VEOX_ROOT);
    let entries = std::fs::read_dir(root)
        .map(|entries| {
            entries
                .filter_map(|entry| {
                    entry
                        .ok()
                        .and_then(|entry| entry.file_name().into_string().ok())
                })
                .take(VEOX_STATUS_ENTRY_LIMIT)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    BrokerExecution::completed(
        json!({
            "accepted": true,
            "operation": "veox.status",
            "root": root.display().to_string(),
            "available": root.exists(),
            "readable": root.is_dir(),
            "entries": entries,
        }),
        vec![evidence("veox.status", "jmcp://veox/status")],
    )
}

pub(super) fn execute_veox_results() -> BrokerExecution {
    let root = Path::new(VEOX_ROOT);
    let candidates = VEOX_RESULT_CANDIDATE_DIRS
        .iter()
        .map(|relative| veox_result_candidate(root, relative))
        .collect::<Vec<_>>();
    let artifact_count = candidates
        .iter()
        .filter_map(|candidate| candidate.get("entries").and_then(Value::as_array))
        .map(Vec::len)
        .sum::<usize>();
    BrokerExecution::completed(
        json!({
            "accepted": true,
            "operation": "veox.results",
            "root": root.display().to_string(),
            "available": root.exists(),
            "readable": root.is_dir(),
            "artifactCount": artifact_count,
            "candidates": candidates,
        }),
        vec![evidence("veox.results", "jmcp://veox/results")],
    )
}

fn veox_result_candidate(root: &Path, relative: &str) -> Value {
    let path = root.join(relative);
    let entries = std::fs::read_dir(&path)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().and_then(veox_result_entry))
                .take(VEOX_RESULT_ENTRY_LIMIT)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "relativePath": relative,
        "available": path.exists(),
        "readable": path.is_dir(),
        "entries": entries,
    })
}

fn veox_result_entry(entry: std::fs::DirEntry) -> Option<Value> {
    let name = entry.file_name().into_string().ok()?;
    let file_type = entry.file_type().ok()?;
    let kind = if file_type.is_dir() {
        "dir"
    } else if file_type.is_file() {
        "file"
    } else if file_type.is_symlink() {
        "symlink"
    } else {
        "other"
    };
    let bytes = if file_type.is_file() {
        entry.metadata().ok().map(|metadata| metadata.len())
    } else {
        None
    };
    Some(json!({
        "name": name,
        "kind": kind,
        "bytes": bytes,
    }))
}
