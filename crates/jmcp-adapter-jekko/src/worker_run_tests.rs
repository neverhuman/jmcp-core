use super::*;

#[test]
fn maps_succeeded_run_with_file_changes_to_artifacts() {
    let structured = json!({
        "job_id": "job-7",
        "status": "succeeded",
        "summary": "patched the parser",
        "report": {
            "files_read": ["src/lib.rs"],
            "files_changed": ["src/parse.rs"],
            "file_changes": [
                {
                    "path": "src/parse.rs",
                    "before_sha256": "aaa",
                    "after_sha256": "bbb"
                }
            ],
            "commands_run": ["cargo test"],
            "failures": []
        },
        "raw_model_summary": "ignored when summary present"
    });
    let outcome = map_worker_outcome(&structured);
    assert!(outcome.success);
    assert_eq!(outcome.run_ref, "job-7");
    assert_eq!(
        outcome.assistant_text.as_deref(),
        Some("patched the parser")
    );
    assert!(outcome.error.is_none());
    assert_eq!(outcome.artifacts.len(), 1);
    let artifact = &outcome.artifacts[0];
    assert_eq!(artifact.kind, "file");
    assert_eq!(artifact.reference, "src/parse.rs");
    assert_eq!(artifact.digest.as_deref(), Some("bbb"));
}

#[test]
fn failed_run_joins_failures_into_error() {
    let structured = json!({
        "job_id": "job-9",
        "status": "failed",
        "summary": "could not build",
        "report": {
            "failures": ["cargo build failed", "missing dependency"]
        }
    });
    let outcome = map_worker_outcome(&structured);
    assert!(!outcome.success);
    assert_eq!(outcome.run_ref, "job-9");
    assert_eq!(
        outcome.error.as_deref(),
        Some("cargo build failed; missing dependency")
    );
}

#[test]
fn failed_run_without_failures_still_reports_error() {
    let structured = json!({
        "job_id": "job-10",
        "status": "failed"
    });
    let outcome = map_worker_outcome(&structured);
    assert!(!outcome.success);
    assert_eq!(outcome.error.as_deref(), Some("jekko worker_run failed"));
}

#[test]
fn error_status_with_failures_surfaces_joined_error() {
    let structured = json!({
        "job_id": "job-err",
        "status": "error",
        "report": {
            "failures": ["router refused", "auth expired"]
        }
    });
    let outcome = map_worker_outcome(&structured);
    assert!(!outcome.success);
    assert_eq!(
        outcome.error.as_deref(),
        Some("router refused; auth expired"),
        "a terminal `error` status with failures must surface them, not just `failed`"
    );
}

#[test]
fn cancelled_status_with_failures_surfaces_joined_error() {
    let structured = json!({
        "job_id": "job-cancel",
        "status": "cancelled",
        "report": {
            "failures": ["operator aborted"]
        }
    });
    let outcome = map_worker_outcome(&structured);
    assert!(!outcome.success);
    assert_eq!(outcome.error.as_deref(), Some("operator aborted"));
}

#[test]
fn running_status_is_not_success_and_has_no_error() {
    let structured = json!({
        "job_id": "job-running",
        "status": "running"
    });
    let outcome = map_worker_outcome(&structured);
    assert!(!outcome.success);
    assert!(outcome.error.is_none());
    assert_eq!(outcome.run_ref, "job-running");
}

#[test]
fn thin_payload_uses_fallbacks() {
    let outcome = map_worker_outcome(&json!({}));
    assert_eq!(outcome.run_ref, "jnoccio-worker");
    assert!(!outcome.success);
    assert!(outcome.assistant_text.is_none());
    assert!(outcome.artifacts.is_empty());
    assert!(outcome.error.is_none());
}

#[test]
fn falls_back_to_raw_model_summary_when_summary_missing() {
    let structured = json!({
        "job_id": "job-3",
        "status": "succeeded",
        "raw_model_summary": "raw chain of thought summary"
    });
    let outcome = map_worker_outcome(&structured);
    assert!(outcome.success);
    assert_eq!(
        outcome.assistant_text.as_deref(),
        Some("raw chain of thought summary")
    );
}

#[test]
fn file_change_without_after_digest_yields_none_digest() {
    let structured = json!({
        "job_id": "job-4",
        "status": "succeeded",
        "report": {
            "file_changes": [
                { "path": "README.md", "before_sha256": "old" }
            ]
        }
    });
    let outcome = map_worker_outcome(&structured);
    assert_eq!(outcome.artifacts.len(), 1);
    assert_eq!(outcome.artifacts[0].reference, "README.md");
    assert!(outcome.artifacts[0].digest.is_none());
}

#[test]
fn status_helpers_read_running_and_job_id() {
    let structured = json!({ "status": "running", "job_id": "abc" });
    assert_eq!(status_of(&structured), Some("running"));
    assert_eq!(job_id_of(&structured), Some("abc".to_owned()));

    let empty_job = json!({ "status": "running", "job_id": "" });
    assert_eq!(job_id_of(&empty_job), None);

    let missing = json!({});
    assert_eq!(status_of(&missing), None);
    assert_eq!(job_id_of(&missing), None);
}

/// Spin up an ephemeral local router that answers every JSON-RPC `tools/call`
/// with the same canned `structuredContent` body, and serve enough connections
/// for the initial `worker_run` plus the bounded detached `job_result` polls.
/// Returns the base URL the [`HttpJekkoClient`] is pointed at.
fn always_router(structured: serde_json::Value, connections: usize) -> String {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": "1",
        "result": { "structuredContent": structured },
    }))
    .unwrap();
    std::thread::spawn(move || {
        for _ in 0..connections {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 8192];
            let _ = stream.read(&mut buf);
            let header = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(body.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://{addr}")
}

fn client_for(base_url: &str) -> HttpJekkoClient {
    HttpJekkoClient {
        http: reqwest::Client::new(),
        jekko_base_url: base_url.to_owned(),
        jnoccio_base_url: base_url.to_owned(),
        api_key: None,
    }
}

fn worker_request() -> JekkoRunRequest {
    JekkoRunRequest {
        prompt: "fix the parser".to_owned(),
        cwd: ".".to_owned(),
        model: "test-model".to_owned(),
    }
}

#[tokio::test]
async fn detached_run_that_never_settles_fails_closed_after_bounded_polls() {
    // A router that always reports `running` with a job_id: the initial
    // worker_run plus every bounded job_result poll stay non-terminal, so the
    // call must fail closed with the detached message rather than hang or
    // silently succeed. One worker_run call + MAX_DETACHED_POLLS job_result
    // polls are served.
    let base_url = always_router(
        json!({ "status": "running", "job_id": "job-detached" }),
        1 + MAX_DETACHED_POLLS,
    );
    let client = client_for(&base_url);

    let error = run_worker(&client, worker_request())
        .await
        .expect_err("a never-settling detached run must fail closed");

    assert!(
        error.to_string().contains("still running (detached)"),
        "err: {error}"
    );
}

#[tokio::test]
async fn detached_run_stuck_queued_keeps_polling_then_fails_closed() {
    // A router that reports a non-terminal `queued` status on the initial
    // worker_run and on every job_result poll must be treated as still in
    // flight: the call keeps polling and then fails closed with the detached
    // message, never a settled error. If `queued` were mis-treated as terminal
    // the polling loop would not be exercised and the bounded fail-closed path
    // would not fire.
    let base_url = always_router(
        json!({ "status": "queued", "job_id": "job-queued" }),
        1 + MAX_DETACHED_POLLS,
    );
    let client = client_for(&base_url);

    let error = run_worker(&client, worker_request())
        .await
        .expect_err("a never-settling queued run must fail closed");

    assert!(
        error.to_string().contains("still running (detached)"),
        "err: {error}"
    );
}
