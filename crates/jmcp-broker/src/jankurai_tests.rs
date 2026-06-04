//! Deterministic, offline tests for [`crate::jankurai::JankuraiCliRuntime`].
//!
//! The auditor subprocess is a [`CannedExec`] and the report read is a
//! [`CannedReader`] returning bytes captured from a real `jankurai 1.5.1`
//! advisory report (checked in under `tests/fixtures/`). No real subprocess and
//! no real filesystem read happen here — the path is fully canned and offline.

use crate::cli::{CliExec, CliInvocation, CliOutput};
use crate::jankurai::{JankuraiAudit, JankuraiCliRuntime, ReportReader};
use crate::BrokerError;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The captured advisory report fixture, modeled by the typed parser.
const ADVISORY_REPORT: &str = include_str!("../tests/fixtures/jankurai-advisory.json");

/// A canned auditor process that records its invocation and returns a zero exit.
struct CannedExec {
    invocations: Mutex<Vec<CliInvocation>>,
    output: CliOutput,
}

impl CannedExec {
    fn ok() -> Arc<Self> {
        Arc::new(Self {
            invocations: Mutex::new(Vec::new()),
            output: CliOutput {
                status: Some(0),
                stdout: b"score=70 raw=90 caps=1 findings=2".to_vec(),
                stderr: Vec::new(),
            },
        })
    }

    fn failing() -> Arc<Self> {
        Arc::new(Self {
            invocations: Mutex::new(Vec::new()),
            output: CliOutput {
                status: Some(3),
                stdout: Vec::new(),
                stderr: b"audit aborted: unreadable target".to_vec(),
            },
        })
    }

    fn last(&self) -> CliInvocation {
        self.invocations
            .lock()
            .expect("invocations lock")
            .last()
            .cloned()
            .expect("an invocation was recorded")
    }
}

#[async_trait]
impl CliExec for CannedExec {
    async fn run(&self, invocation: CliInvocation) -> crate::Result<CliOutput> {
        self.invocations
            .lock()
            .expect("invocations lock")
            .push(invocation);
        Ok(self.output.clone())
    }
}

/// A canned report reader returning the captured fixture bytes.
struct CannedReader {
    bytes: Vec<u8>,
}

impl CannedReader {
    fn with(bytes: impl Into<Vec<u8>>) -> Arc<Self> {
        Arc::new(Self {
            bytes: bytes.into(),
        })
    }
}

impl ReportReader for CannedReader {
    fn read(&self, _path: &Path) -> crate::Result<Vec<u8>> {
        Ok(self.bytes.clone())
    }
}

fn runtime(exec: Arc<CannedExec>, reader: Arc<dyn ReportReader>) -> JankuraiCliRuntime {
    JankuraiCliRuntime::with_reader(
        "/home/ubuntu/.local/bin/jankurai",
        Duration::from_secs(30),
        exec,
        reader,
    )
}

#[tokio::test]
async fn audit_runs_advisory_command_and_parses_report() {
    let exec = CannedExec::ok();
    let reader = CannedReader::with(ADVISORY_REPORT.as_bytes().to_vec());
    let jankurai = runtime(exec.clone(), reader);

    let dir = PathBuf::from("/home/ubuntu/jmcp-worktrees/godmode-broker");
    let report_path = PathBuf::from("/tmp/jank-out.json");
    let audit = jankurai
        .audit(&dir, &report_path)
        .await
        .expect("audit parses");

    // The exact advisory command line was issued to the subprocess.
    let invocation = exec.last();
    assert_eq!(
        invocation.args,
        vec![
            "audit".to_owned(),
            dir.display().to_string(),
            "--mode".to_owned(),
            "advisory".to_owned(),
            "--json".to_owned(),
            report_path.display().to_string(),
        ]
    );

    // The typed fields match the captured report.
    assert_eq!(audit.score, 70);
    assert_eq!(audit.raw_score, 90);
    assert_eq!(audit.cap_count(), 1);
    assert_eq!(audit.caps[0].name, "fallback-soup-in-product-code");
    assert_eq!(audit.decision.status, "advisory");
    assert_eq!(audit.decision.minimum_score, 85);
    assert!(audit.decision.passed);
    assert!(audit.has_hard_finding());
    assert_eq!(audit.decision.hard_findings, 1);
    assert_eq!(audit.decision.soft_findings, 1);
}

#[tokio::test]
async fn findings_parse_with_optional_line() {
    let reader = CannedReader::with(ADVISORY_REPORT.as_bytes().to_vec());
    let jankurai = runtime(CannedExec::ok(), reader);

    let audit = jankurai
        .audit(
            &PathBuf::from("/home/ubuntu/jmcp-worktrees/godmode-broker"),
            &PathBuf::from("/tmp/jank-out.json"),
        )
        .await
        .expect("audit parses");

    assert_eq!(audit.findings.len(), 2);

    let shape = &audit.findings[0];
    assert_eq!(shape.severity, "medium");
    assert_eq!(shape.category, "shape");
    assert_eq!(shape.hardness, "soft");
    assert_eq!(shape.rule_id, "HLT-001-DEAD-MARKER");
    assert!((shape.confidence - 0.76).abs() < 1e-9);
    // The shape finding is not line-bound.
    assert_eq!(shape.line, None);
    assert!(!shape.evidence.is_empty());

    let vibe = &audit.findings[1];
    assert_eq!(vibe.severity, "high");
    assert_eq!(vibe.hardness, "hard");
    // The line-bound finding carries its source line.
    assert_eq!(vibe.line, Some(287));
}

#[tokio::test]
async fn failing_auditor_never_reaches_report_read() {
    let exec = CannedExec::failing();
    // A reader that would panic if consulted proves the failing exit short-circuits.
    let reader = CannedReader::with(b"unreachable".to_vec());
    let jankurai = runtime(exec, reader);

    let err = jankurai
        .audit(
            &PathBuf::from("/home/ubuntu/jmcp-worktrees/godmode-broker"),
            &PathBuf::from("/tmp/jank-out.json"),
        )
        .await
        .expect_err("a non-zero auditor exit must fail closed");
    match err {
        BrokerError::NonZeroExit { tool, status, .. } => {
            assert_eq!(tool, "jankurai");
            assert_eq!(status, 3);
        }
        other => panic!("expected NonZeroExit, got {other:?}"),
    }
}

#[tokio::test]
async fn undecodable_report_is_a_typed_artifact_error() {
    let reader = CannedReader::with(b"{ not valid json".to_vec());
    let jankurai = runtime(CannedExec::ok(), reader);

    let err = jankurai
        .audit(
            &PathBuf::from("/home/ubuntu/jmcp-worktrees/godmode-broker"),
            &PathBuf::from("/tmp/jank-out.json"),
        )
        .await
        .expect_err("garbage report must be a typed artifact error");
    match err {
        BrokerError::Artifact { tool, path, .. } => {
            assert_eq!(tool, "jankurai");
            assert_eq!(path, "/tmp/jank-out.json");
        }
        other => panic!("expected Artifact error, got {other:?}"),
    }
}

#[tokio::test]
async fn report_missing_required_score_fails_closed() {
    // A well-formed object that omits the required `score` scalar must not be
    // coerced into an invented zero; it is a typed artifact error.
    let reader = CannedReader::with(
        br#"{"raw_score":90,"decision":{"status":"advisory","minimum_score":85,"passed":true,"hard_findings":0,"soft_findings":0}}"#
            .to_vec(),
    );
    let jankurai = runtime(CannedExec::ok(), reader);

    let err = jankurai
        .audit(
            &PathBuf::from("/home/ubuntu/jmcp-worktrees/godmode-broker"),
            &PathBuf::from("/tmp/jank-out.json"),
        )
        .await
        .expect_err("a missing score must fail closed");
    assert!(matches!(err, BrokerError::Artifact { .. }));
}

#[tokio::test]
async fn from_report_bytes_ignores_unmodeled_fields() {
    // The fixture carries auditor_version / schema_version the parser does not
    // model; serde ignores them and the typed audit still parses.
    let audit = JankuraiAudit::from_report_bytes("/tmp/x.json", ADVISORY_REPORT.as_bytes())
        .expect("parses with extra fields present");
    assert_eq!(audit.score, 70);
}
