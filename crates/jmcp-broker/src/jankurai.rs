//! Structured Jankurai audit path: the engine for a structured Jankurai oracle.
//!
//! [`JankuraiCliRuntime`] is a thin client over [`CliRuntime`]. It runs
//! `jankurai audit <dir> --mode advisory --json <out>` as a bounded subprocess,
//! reads the JSON report the auditor writes, and parses it into a typed
//! [`JankuraiAudit`] (score / raw score / caps / findings / decision).
//!
//! The field set is modeled directly against a real `jankurai 1.5.1` advisory
//! report (auditor 1.6.0, schema 1.9.0): the report is a JSON object whose
//! top-level `score`, `raw_score`, `caps_applied`, `decision`, and `findings`
//! fields are the audit signal. The parser reads exactly those fields and only
//! reports a score the auditor itself emitted — an unreadable or undecodable
//! report is a typed [`BrokerError::Artifact`].
//!
//! Process execution is delegated to [`CliRuntime`], so the same injectable
//! [`crate::cli::CliExec`] makes this path deterministic and offline in tests.

use crate::cli::{CliExec, CliRuntime, CliSpec};
use crate::{BrokerError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The advisory decision block of a Jankurai report.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct JankuraiDecision {
    /// Run mode the auditor was invoked in (e.g. `advisory`).
    pub status: String,
    /// The score floor the report is measured against.
    pub minimum_score: i64,
    /// Whether the report cleared the decision gate.
    pub passed: bool,
    /// Count of hard (gating) findings.
    pub hard_findings: i64,
    /// Count of soft (advisory) findings.
    pub soft_findings: i64,
}

/// One Jankurai finding, carrying the fields a structured oracle reasons over.
///
/// Optional fields are absent on some findings (for example `line` only appears
/// on findings bound to a source line), so they decode to `None` rather than
/// failing the parse.
///
/// `confidence` is a float, so this type is `PartialEq` but not `Eq`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct JankuraiFinding {
    /// Severity label (e.g. `high`, `medium`).
    pub severity: String,
    /// Finding category (e.g. `shape`, `vibe`).
    pub category: String,
    /// Repository-relative path the finding points at.
    pub path: String,
    /// Human-readable description of the problem.
    pub problem: String,
    /// Suggested remediation for an agent.
    #[serde(default)]
    pub agent_fix: String,
    /// Supporting evidence strings.
    #[serde(default)]
    pub evidence: Vec<String>,
    /// Stable rule identifier (e.g. `HLT-001-DEAD-MARKER`).
    #[serde(default)]
    pub rule_id: String,
    /// Whether the finding is `hard` (gating) or `soft` (advisory).
    #[serde(default)]
    pub hardness: String,
    /// Auditor confidence in the finding, in `[0, 1]`.
    #[serde(default)]
    pub confidence: f64,
    /// Source line, present only on line-bound findings.
    #[serde(default)]
    pub line: Option<i64>,
}

/// A single applied score cap, modeled as a typed name plus the count of
/// findings that share the cap's rule (the report expresses caps as the names
/// in `caps_applied`).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct JankuraiCap {
    /// The cap name as emitted in `caps_applied`.
    pub name: String,
}

/// A typed, structured Jankurai audit result parsed from the JSON report.
///
/// Contains [`JankuraiFinding`]s (which carry a float confidence), so this type
/// is `PartialEq` but not `Eq`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct JankuraiAudit {
    /// The capped score the auditor reports.
    pub score: i64,
    /// The pre-cap raw score.
    pub raw_score: i64,
    /// The applied score caps.
    pub caps: Vec<JankuraiCap>,
    /// The advisory decision block.
    pub decision: JankuraiDecision,
    /// Every finding the report carried.
    pub findings: Vec<JankuraiFinding>,
}

impl JankuraiAudit {
    /// Decode a typed audit from the raw report bytes the auditor wrote.
    ///
    /// The report is the wire schema; this is the only place the field names
    /// are bound. A body that is not the expected object — or that omits a
    /// required scalar like `score` — is a typed [`BrokerError::Artifact`].
    pub fn from_report_bytes(path: &str, bytes: &[u8]) -> Result<Self> {
        let raw: RawReport =
            serde_json::from_slice(bytes).map_err(|err| BrokerError::Artifact {
                tool: "jankurai".to_owned(),
                path: path.to_owned(),
                detail: format!("report JSON did not match the audit schema: {err}"),
            })?;
        let caps = raw
            .caps_applied
            .into_iter()
            .map(|name| JankuraiCap { name })
            .collect();
        Ok(Self {
            score: raw.score,
            raw_score: raw.raw_score,
            caps,
            decision: raw.decision,
            findings: raw.findings,
        })
    }

    /// Count of applied caps.
    pub fn cap_count(&self) -> usize {
        self.caps.len()
    }

    /// Whether any hard (gating) finding is present.
    pub fn has_hard_finding(&self) -> bool {
        self.decision.hard_findings > 0
    }
}

/// The exact subset of the Jankurai report this crate binds to. Fields the
/// oracle does not consume are intentionally not modeled; `serde` ignores them.
#[derive(Debug, Deserialize)]
struct RawReport {
    score: i64,
    raw_score: i64,
    #[serde(default)]
    caps_applied: Vec<String>,
    decision: JankuraiDecision,
    #[serde(default)]
    findings: Vec<JankuraiFinding>,
}

/// A structured Jankurai client built on a [`CliRuntime`].
///
/// It runs the audit subprocess, then reads the JSON report the auditor wrote
/// to a caller-chosen path and parses it into a [`JankuraiAudit`]. Both the
/// subprocess layer and the report read are explicit and fail-closed: a
/// non-zero auditor exit surfaces as the runtime's [`BrokerError::NonZeroExit`]
/// and an unreadable report as [`BrokerError::Artifact`].
pub struct JankuraiCliRuntime {
    runtime: CliRuntime,
    report_reader: Arc<dyn ReportReader>,
}

/// Reads the bytes of a report the auditor wrote. Production reads the file;
/// tests inject canned bytes so the path is offline and deterministic.
pub trait ReportReader: Send + Sync {
    /// Read the report at `path` into bytes, or a typed artifact error.
    fn read(&self, path: &Path) -> Result<Vec<u8>>;
}

/// Production [`ReportReader`] over the filesystem.
pub struct FileReportReader;

impl ReportReader for FileReportReader {
    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        std::fs::read(path).map_err(|err| BrokerError::Artifact {
            tool: "jankurai".to_owned(),
            path: path.display().to_string(),
            detail: format!("could not read report file: {err}"),
        })
    }
}

impl JankuraiCliRuntime {
    /// Build a structured Jankurai client driving `program` over `exec`, with
    /// `timeout` per audit, reading reports via the filesystem.
    pub fn new(program: impl Into<PathBuf>, timeout: Duration, exec: Arc<dyn CliExec>) -> Self {
        Self::with_reader(program, timeout, exec, Arc::new(FileReportReader))
    }

    /// Build a structured Jankurai client with an explicit [`ReportReader`].
    /// Tests inject a canned reader to stay offline; production uses the
    /// filesystem reader via [`new`](Self::new).
    pub fn with_reader(
        program: impl Into<PathBuf>,
        timeout: Duration,
        exec: Arc<dyn CliExec>,
        report_reader: Arc<dyn ReportReader>,
    ) -> Self {
        // The auditor is invoked from the directory it audits, so the spec's
        // working directory and the audited directory are passed per call.
        let spec = CliSpec::new("jankurai", program, std::path::PathBuf::from("."), timeout);
        Self {
            runtime: CliRuntime::new(spec, exec),
            report_reader,
        }
    }

    /// The underlying CLI runtime, exposed for discovery and health.
    pub fn runtime(&self) -> &CliRuntime {
        &self.runtime
    }

    /// Run `jankurai audit <dir> --mode advisory --json <report_path>` against
    /// `dir`, then read and parse the report the auditor wrote.
    ///
    /// `report_path` must be where the auditor is told to write `--json`; this
    /// method passes that exact path to the subprocess and reads it back, so
    /// the parsed audit is honestly the bytes the auditor produced.
    pub async fn audit(&self, dir: &Path, report_path: &Path) -> Result<JankuraiAudit> {
        let args = vec![
            "audit".to_owned(),
            dir.display().to_string(),
            "--mode".to_owned(),
            "advisory".to_owned(),
            "--json".to_owned(),
            report_path.display().to_string(),
        ];
        // run_args enforces a zero exit, so a non-zero auditor run never reaches
        // the report read; it surfaces as BrokerError::NonZeroExit.
        self.runtime.run_args(args).await?;
        let bytes = self.report_reader.read(report_path)?;
        JankuraiAudit::from_report_bytes(&report_path.display().to_string(), &bytes)
    }
}
