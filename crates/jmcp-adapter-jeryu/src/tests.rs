use super::*;
use async_trait::async_trait;
use jmcp_adapter_sdk::Adapter;
use jmcp_domain::WorkOrder;
use serde_json::json;
use std::sync::Arc;

struct StubClient {
    run: JeryuCiRun,
}

#[async_trait]
impl JeryuClient for StubClient {
    async fn health(&self) -> Result<()> {
        Ok(())
    }

    async fn ci_run_evidence(&self, _run_id: &str) -> Result<JeryuCiRun> {
        Ok(self.run.clone())
    }
}

struct DownClient;

#[async_trait]
impl JeryuClient for DownClient {
    async fn health(&self) -> Result<()> {
        anyhow::bail!("forge down")
    }

    async fn ci_run_evidence(&self, _run_id: &str) -> Result<JeryuCiRun> {
        anyhow::bail!("forge unreachable")
    }
}

/// A live forge that has no run for an empty id: an empty `run_id` resolves to
/// no CI run, exactly as the real `GET .../ci/runs//evidence` returns non-2xx.
struct NoSuchRunClient {
    run: JeryuCiRun,
}

#[async_trait]
impl JeryuClient for NoSuchRunClient {
    async fn health(&self) -> Result<()> {
        Ok(())
    }

    async fn ci_run_evidence(&self, run_id: &str) -> Result<JeryuCiRun> {
        if run_id.is_empty() {
            anyhow::bail!("jeryu ci evidence returned 404 Not Found");
        }
        Ok(self.run.clone())
    }
}

fn adapter_with(run: JeryuCiRun) -> JeryuAdapter {
    JeryuAdapter::new(Arc::new(StubClient { run }))
}

fn ok_run() -> JeryuCiRun {
    JeryuCiRun {
        run_id: "run-42".to_owned(),
        status: Some("success".to_owned()),
        commit_sha: Some("deadbeef".to_owned()),
        artifacts: vec![JeryuArtifact {
            kind: "junit".to_owned(),
            reference: "junit.xml".to_owned(),
            digest: Some("abc".to_owned()),
        }],
    }
}

#[test]
fn default_base_url_matches_live_jeryu_api_port() {
    assert_eq!(preferred_base_url(None, None), "http://127.0.0.1:8787");
}

#[test]
fn jmcp_prefixed_jeryu_url_is_accepted_as_fallback() {
    assert_eq!(
        preferred_base_url(None, Some("http://127.0.0.1:18787".to_owned())),
        "http://127.0.0.1:18787"
    );
}

#[test]
fn adapter_specific_jeryu_base_url_takes_precedence() {
    assert_eq!(
        preferred_base_url(
            Some("http://127.0.0.1:8799".to_owned()),
            Some("http://127.0.0.1:8787".to_owned()),
        ),
        "http://127.0.0.1:8799"
    );
}

#[tokio::test]
async fn maps_ci_run_to_evidence() {
    let adapter = adapter_with(ok_run());
    let work_order = WorkOrder::submit("t/jeryu/e", "jeryu.ci", json!({"run_id": "run-42"}));
    let evidence = adapter.execute(&work_order).await.unwrap();
    assert_eq!(evidence[0].kind, "jeryu.ci-run");
    assert_eq!(evidence[0].uri, "jeryu://ci/run/run-42");
    assert!(evidence
        .iter()
        .any(|e| e.kind == "jeryu.ci-run.commit" && e.uri == "jeryu://commit/deadbeef"));
    assert!(evidence
        .iter()
        .any(|e| e.kind == "jeryu.artifact.junit"
            && e.uri == "jeryu://artifact/junit.xml#sha256:abc"));
    assert!(evidence
        .iter()
        .any(|e| e.kind == "jeryu.ci-run.digest" && e.uri.starts_with("sha256:")));
}

#[tokio::test]
async fn evidence_snapshot_kind_is_accepted() {
    let adapter = adapter_with(ok_run());
    let work_order = WorkOrder::submit("t/jeryu/e", "jeryu.snapshot", json!({"run_id": "run-42"}));
    assert!(adapter.execute(&work_order).await.is_ok());
}

#[tokio::test]
async fn unknown_kind_fails_closed() {
    let adapter = adapter_with(ok_run());
    let work_order = WorkOrder::submit("t/jeryu/e", "unrelated.kind", json!({}));
    assert!(adapter.execute(&work_order).await.is_err());
}

#[tokio::test]
async fn missing_run_id_fails_closed() {
    let adapter = adapter_with(ok_run());
    let work_order = WorkOrder::submit("t/jeryu/e", "jeryu.ci", json!({}));
    assert!(adapter.execute(&work_order).await.is_err());
}

#[tokio::test]
async fn empty_run_id_fails_closed() {
    // An empty-string run_id must fail closed: a forge with no such run resolves
    // it to nothing, so execute is Err and never emits a `jeryu://ci/run/` URI.
    let adapter = JeryuAdapter::new(Arc::new(NoSuchRunClient { run: ok_run() }));
    let work_order = WorkOrder::submit("t/jeryu/e", "jeryu.ci", json!({"run_id": ""}));
    let result = adapter.execute(&work_order).await;
    assert!(
        result.is_err(),
        "an empty run_id must fail closed, not resolve to a run uri"
    );
}

#[tokio::test]
async fn unreachable_forge_errors() {
    let adapter = JeryuAdapter::new(Arc::new(DownClient));
    let work_order = WorkOrder::submit("t/jeryu/e", "jeryu.ci", json!({"run_id": "run-42"}));
    assert!(adapter.execute(&work_order).await.is_err());
}

fn digest_uri(run: &JeryuCiRun) -> String {
    evidence_for(run)
        .into_iter()
        .find(|e| e.kind == "jeryu.ci-run.digest")
        .map(|e| e.uri)
        .expect("digest evidence present")
}

#[test]
fn digest_binds_commit_sha() {
    // HIGH-1: two runs differing only in commit_sha must yield distinct digests.
    let mut a = ok_run();
    a.commit_sha = Some("aaaaaaa".to_owned());
    let mut b = ok_run();
    b.commit_sha = Some("bbbbbbb".to_owned());
    assert_ne!(
        digest_uri(&a),
        digest_uri(&b),
        "distinct commit_sha must produce distinct digests"
    );
}

#[test]
fn digest_binds_artifact_digest() {
    // HIGH-1: two runs differing only in an artifact digest must differ.
    let mut a = ok_run();
    a.artifacts[0].digest = Some("aaa".to_owned());
    let mut b = ok_run();
    b.artifacts[0].digest = Some("bbb".to_owned());
    assert_ne!(
        digest_uri(&a),
        digest_uri(&b),
        "distinct artifact digests must produce distinct run digests"
    );
}

#[test]
fn failed_run_emits_status_evidence() {
    // HIGH-2: a failed run emits explicit status-bearing evidence.
    let mut run = ok_run();
    run.status = Some("failure".to_owned());
    let evidence = evidence_for(&run);
    assert!(
        evidence
            .iter()
            .any(|e| e.kind == "jeryu.ci-run.status"
                && e.uri == "jeryu://ci/run/run-42/status/failure"),
        "a run with a status must emit jeryu.ci-run.status evidence"
    );
}

#[test]
fn empty_artifact_kind_uses_unknown() {
    // LOW-a: empty artifact.kind -> "jeryu.artifact.unknown", no trailing dot.
    let mut run = ok_run();
    run.artifacts[0].kind = String::new();
    let evidence = evidence_for(&run);
    assert!(
        evidence.iter().any(|e| e.kind == "jeryu.artifact.unknown"),
        "empty artifact kind must map to jeryu.artifact.unknown"
    );
    assert!(
        !evidence.iter().any(|e| e.kind == "jeryu.artifact."),
        "empty artifact kind must not produce a trailing-dot kind"
    );
}

#[test]
fn artifact_digest_not_double_prefixed() {
    // LOW-b: an already sha256:-prefixed digest must not become sha256:sha256:.
    let mut run = ok_run();
    run.artifacts[0].digest = Some("sha256:abc".to_owned());
    let evidence = evidence_for(&run);
    assert!(
        evidence
            .iter()
            .any(|e| e.kind == "jeryu.artifact.junit" && e.uri.contains("sha256:abc")),
        "digest evidence missing"
    );
    assert!(
        !evidence.iter().any(|e| e.uri.contains("sha256:sha256:")),
        "digest must not be double-prefixed with sha256:"
    );
}

#[test]
fn artifact_reference_preserved_with_digest() {
    // LOW-c: the reference is preserved even when a digest is present.
    let mut run = ok_run();
    run.artifacts[0].reference = "junit.xml".to_owned();
    run.artifacts[0].digest = Some("abc".to_owned());
    let evidence = evidence_for(&run);
    assert!(
        evidence
            .iter()
            .any(|e| e.kind == "jeryu.artifact.junit" && e.uri.contains("junit.xml")),
        "artifact reference must be preserved even when a digest is present"
    );
}

#[test]
fn service_card_advertises_forge_capabilities() {
    let card = JeryuAdapter::default().service_card();
    assert_eq!(card.name, "jeryu");
    assert!(card.capabilities.iter().any(|c| c == "ci-evidence"));
}
