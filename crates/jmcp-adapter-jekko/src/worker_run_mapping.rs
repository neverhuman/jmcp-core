use crate::{JekkoArtifact, JekkoRunOutcome};
use serde::Deserialize;
use serde_json::Value;

/// Permissive view of the `worker_run` / `worker_team` structured result. Every
/// field is optional or defaulted so an evolving router payload still parses.
#[derive(Debug, Default, Deserialize)]
struct WorkerStructured {
    #[serde(default)]
    job_id: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    report: WorkerReport,
    #[serde(default)]
    raw_model_summary: Option<String>,
}

/// The worker's structured report: what it read, changed, ran, and failed at.
///
/// `files_read` / `files_changed` / `commands_run` are part of the router's
/// wire contract and are parsed (permissively) even though only `file_changes`
/// and `failures` feed the current outcome mapping; keeping them documents the
/// full shape and is forward-compatible with richer evidence.
#[derive(Debug, Default, Deserialize)]
#[allow(dead_code)]
struct WorkerReport {
    #[serde(default)]
    files_read: Vec<String>,
    #[serde(default)]
    files_changed: Vec<String>,
    #[serde(default)]
    file_changes: Vec<WorkerFileChange>,
    #[serde(default)]
    commands_run: Vec<String>,
    #[serde(default)]
    failures: Vec<String>,
}

/// One concrete file mutation with before/after content digests. `before_sha256`
/// is part of the wire contract (parsed permissively); only `after_sha256` is
/// surfaced as the artifact digest today.
#[derive(Debug, Default, Deserialize)]
#[allow(dead_code)]
struct WorkerFileChange {
    #[serde(default)]
    path: String,
    #[serde(default)]
    before_sha256: Option<String>,
    #[serde(default)]
    after_sha256: Option<String>,
}

#[derive(Debug)]
enum WorkerPayload {
    Structured(WorkerStructured),
    Thin,
}

/// `structuredContent.status` as a borrowed string, if present.
pub(super) fn status_of(structured: &Value) -> Option<&str> {
    structured.get("status").and_then(Value::as_str)
}

/// `structuredContent.job_id` as an owned non-empty string, if present.
pub(super) fn job_id_of(structured: &Value) -> Option<String> {
    non_empty_owned(
        structured
            .get("job_id")
            .and_then(Value::as_str)
            .map(str::to_owned),
    )
}

/// Pure mapping from a `worker_run`/`job_result` `structuredContent` value to a
/// normalized [`JekkoRunOutcome`]. No network, no clock: deterministic so the
/// mapping is unit-tested in isolation.
///
/// - `run_ref` = `job_id` (thin response id `"jnoccio-worker"`).
/// - `assistant_text` = `summary`, else `raw_model_summary`.
/// - `artifacts` = one `kind:"file"` artifact per `report.file_changes` entry,
///   `reference` = path, `digest` = `after_sha256`.
/// - `success` = `status == "succeeded"`.
/// - `error` = joined non-empty `report.failures` regardless of status, else a
///   generic message for a terminal-failure status, else `None`.
pub fn map_worker_outcome(structured: &Value) -> JekkoRunOutcome {
    match worker_payload(structured) {
        WorkerPayload::Structured(worker) => map_structured_worker(worker),
        WorkerPayload::Thin => JekkoRunOutcome {
            run_ref: "jnoccio-worker".to_owned(),
            assistant_text: None,
            artifacts: Vec::new(),
            success: false,
            error: None,
        },
    }
}

fn map_structured_worker(worker: WorkerStructured) -> JekkoRunOutcome {
    let status = match worker.status.as_deref() {
        Some(status) => status,
        None => "",
    };
    let success = status == "succeeded";

    let assistant_text = match non_empty_owned(worker.summary) {
        Some(text) => Some(text),
        None => non_empty_owned(worker.raw_model_summary),
    };

    let artifacts = worker
        .report
        .file_changes
        .iter()
        .map(|change| JekkoArtifact {
            kind: "file".to_owned(),
            reference: change.path.clone(),
            digest: change.after_sha256.clone(),
        })
        .collect();

    let joined_failures = worker.report.failures.join("; ");
    let is_terminal_failure = matches!(
        status,
        "failed" | "error" | "cancelled" | "canceled" | "timeout" | "aborted"
    );
    let error = if !joined_failures.is_empty() {
        // Concrete failures are evidence regardless of the exact status string
        // an evolving router emits; always surface them.
        Some(joined_failures)
    } else if is_terminal_failure {
        Some("jekko worker_run failed".to_owned())
    } else {
        None
    };

    JekkoRunOutcome {
        run_ref: run_ref_or_default(worker.job_id),
        assistant_text,
        artifacts,
        success,
        error,
    }
}

fn worker_payload(structured: &Value) -> WorkerPayload {
    match structured.as_object() {
        Some(object) => WorkerPayload::Structured(WorkerStructured {
            job_id: string_value(object.get("job_id")),
            status: string_value(object.get("status")),
            summary: string_value(object.get("summary")),
            report: worker_report(object.get("report")),
            raw_model_summary: string_value(object.get("raw_model_summary")),
        }),
        None => WorkerPayload::Thin,
    }
}

fn worker_report(value: Option<&serde_json::Value>) -> WorkerReport {
    let Some(report) = value.and_then(Value::as_object) else {
        return WorkerReport::default();
    };
    WorkerReport {
        files_read: string_array(report.get("files_read")),
        files_changed: string_array(report.get("files_changed")),
        file_changes: report
            .get("file_changes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(worker_file_change)
            .collect(),
        commands_run: string_array(report.get("commands_run")),
        failures: string_array(report.get("failures")),
    }
}

fn worker_file_change(value: &Value) -> Option<WorkerFileChange> {
    let change = value.as_object()?;
    let path = match string_value(change.get("path")) {
        Some(path) if !path.is_empty() => path,
        _ => return None,
    };
    Some(WorkerFileChange {
        path,
        before_sha256: string_value(change.get("before_sha256")),
        after_sha256: string_value(change.get("after_sha256")),
    })
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

fn string_value(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

fn run_ref_or_default(job_id: Option<String>) -> String {
    match non_empty_owned(job_id) {
        Some(value) => value,
        None => "jnoccio-worker".to_owned(),
    }
}

fn non_empty_owned(value: Option<String>) -> Option<String> {
    match value {
        Some(value) if !value.is_empty() => Some(value),
        _ => None,
    }
}
