use crate::routes_fleet_board_support::{
    artifact_state_for, bool_field, f64_field, fleet_board_path, git_dirty_count, git_output,
    home_dir, i32_field, i64_field, jeryu_gate_for, newest_mtime_epoch, now_epoch,
    optional_string_field, string_array_field, string_field, usize_field, RunnerSnapshot,
};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct FleetBoardError {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct FleetBoardTotals {
    pub repo_count: usize,
    pub audited: usize,
    pub failed: usize,
    pub min_score: Option<i32>,
    pub max_score: Option<i32>,
    pub average_score: Option<f64>,
    pub total_hard_findings: usize,
    pub below_threshold: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct FleetBoardRepo {
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
    pub host: Option<String>,
    pub dirty: Option<usize>,
    pub dirty_files: Option<usize>,
    pub last_commit_sha: Option<String>,
    pub head_sha: Option<String>,
    pub last_commit_when: Option<String>,
    pub last_commit_epoch: Option<i64>,
    pub last_binary_epoch: Option<i64>,
    pub last_tests_epoch: Option<i64>,
    pub version: Option<String>,
    pub ci_configured: bool,
    pub score: Option<i32>,
    pub raw: Option<i32>,
    #[serde(default)]
    pub caps: Vec<String>,
    pub caps_count: Option<i32>,
    pub hard_findings: Option<i32>,
    pub hl_level: Option<String>,
    pub score_source: Option<String>,
    pub score_freshness: String,
    pub active_runner_count: usize,
    pub runner_busy: bool,
    pub runner_hint: Option<String>,
    pub main_ci_age_seconds: Option<i64>,
    pub jeryu_gate: String,
    pub artifact_state: FleetBoardArtifactState,
    #[serde(default)]
    pub top_findings: Vec<String>,
    #[serde(default)]
    pub top_tool_opportunities: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct FleetBoardArtifactState {
    pub local: String,
    pub dev_canary: String,
    pub prod: String,
    pub release: String,
    pub promote: String,
    pub latest_sha: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct FleetBoardPayload {
    pub generated_at_note: String,
    pub schema: String,
    #[serde(default)]
    pub repos: Vec<FleetBoardRepo>,
    pub totals: FleetBoardTotals,
    #[serde(default)]
    pub errors: Vec<FleetBoardError>,
}

pub(crate) async fn fleet_board() -> Json<Value> {
    Json(json!(read_fleet_board()))
}

pub(crate) fn read_fleet_board() -> FleetBoardPayload {
    let path = fleet_board_path();
    read_fleet_board_at(&path)
}

fn read_fleet_board_at(path: &Path) -> FleetBoardPayload {
    match std::fs::read_to_string(path) {
        Ok(text) => match parse_fleet_board_text(&text) {
            Ok(board) => board,
            Err(err) => degraded_fleet_board(format!("{}: {err}", path.to_string_lossy())),
        },
        Err(err) => degraded_fleet_board(format!("{}: {err}", path.to_string_lossy())),
    }
}

fn degraded_fleet_board(reason: String) -> FleetBoardPayload {
    FleetBoardPayload {
        generated_at_note: format!("fleet board unavailable: {reason}"),
        schema: "fleet-board.schema.md".to_owned(),
        repos: Vec::new(),
        totals: FleetBoardTotals {
            repo_count: 0,
            audited: 0,
            failed: 0,
            min_score: None,
            max_score: None,
            average_score: None,
            total_hard_findings: 0,
            below_threshold: 0,
        },
        errors: Vec::new(),
    }
}

fn parse_fleet_board_text(text: &str) -> Result<FleetBoardPayload, String> {
    let value: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let root = value
        .as_object()
        .ok_or_else(|| "fleet board root must be an object".to_owned())?;
    let home = home_dir();
    let runner_snapshot = RunnerSnapshot::from_home(home.as_deref());
    let now_epoch = now_epoch();
    let repos = root
        .get("repos")
        .and_then(Value::as_array)
        .ok_or_else(|| "fleet board repos must be an array".to_owned())?
        .iter()
        .filter_map(|value| {
            normalize_fleet_board_repo(value, &runner_snapshot, home.as_deref(), now_epoch)
        })
        .collect::<Vec<_>>();
    Ok(FleetBoardPayload {
        generated_at_note: match string_field(&value, "generated_at_note") {
            Some(note) => note,
            None => "fleet board generated without note".to_owned(),
        },
        schema: match string_field(&value, "schema") {
            Some(schema) => schema,
            None => "fleet-board.schema.md".to_owned(),
        },
        totals: normalize_fleet_board_totals(root.get("totals"), &repos),
        repos,
        errors: normalize_fleet_board_errors(root.get("errors")),
    })
}

fn normalize_fleet_board_repo(
    value: &Value,
    runner_snapshot: &RunnerSnapshot,
    home: Option<&Path>,
    now_epoch: i64,
) -> Option<FleetBoardRepo> {
    let name = string_field(value, "name")?;
    let path = string_field(value, "path")?;
    let input_dirty = usize_field(value, "dirty_files").or_else(|| usize_field(value, "dirty"));
    let dirty_files = input_dirty.or_else(|| git_dirty_count(Path::new(&path)));
    let input_sha =
        string_field(value, "head_sha").or_else(|| string_field(value, "last_commit_sha"));
    let resolved_sha =
        git_output(Path::new(&path), &["rev-parse", "HEAD"]).or_else(|| input_sha.clone());
    let last_commit_epoch = i64_field(value, "last_commit_epoch").or_else(|| {
        git_output(Path::new(&path), &["log", "-1", "--format=%ct"])
            .and_then(|text| text.parse().ok())
    });
    let last_binary_epoch = i64_field(value, "last_binary_epoch")
        .or_else(|| newest_mtime_epoch(&Path::new(&path).join("target").join("release")));
    let last_tests_epoch = i64_field(value, "last_tests_epoch");
    let score_source = optional_string_field(value, "score_source");
    let score_freshness = match string_field(value, "score_freshness") {
        Some(freshness) => freshness,
        None => infer_score_freshness(score_source.as_deref(), last_commit_epoch, last_tests_epoch),
    };
    let main_ci_age_seconds = match (
        bool_field(value, "ci_configured").unwrap_or(false),
        last_tests_epoch,
    ) {
        (true, Some(epoch)) => Some(now_epoch.saturating_sub(epoch)),
        _ => None,
    };
    let artifact_state = artifact_state_for(home, &name, resolved_sha.as_deref());
    let jeryu_gate = jeryu_gate_for(home, &name, resolved_sha.as_deref(), &artifact_state);
    let (caps, caps_count) = normalize_caps(value.get("caps"));

    Some(FleetBoardRepo {
        name,
        path,
        branch: optional_string_field(value, "branch"),
        host: optional_string_field(value, "host"),
        dirty: dirty_files,
        dirty_files,
        last_commit_sha: input_sha.clone(),
        head_sha: resolved_sha.clone(),
        last_commit_when: optional_string_field(value, "last_commit_when"),
        last_commit_epoch,
        last_binary_epoch,
        last_tests_epoch,
        version: optional_string_field(value, "version"),
        ci_configured: bool_field(value, "ci_configured").unwrap_or(false),
        score: i32_field(value, "score"),
        raw: i32_field(value, "raw"),
        caps,
        caps_count,
        hard_findings: i32_field(value, "hard_findings"),
        hl_level: optional_string_field(value, "hl_level"),
        score_source,
        score_freshness,
        active_runner_count: runner_snapshot.active_count,
        runner_busy: runner_snapshot.busy,
        runner_hint: runner_snapshot.hint.clone(),
        main_ci_age_seconds,
        jeryu_gate,
        artifact_state,
        top_findings: string_array_field(value, "top_findings"),
        top_tool_opportunities: string_array_field(value, "top_tool_opportunities"),
    })
}

fn normalize_fleet_board_totals(
    totals: Option<&Value>,
    repos: &[FleetBoardRepo],
) -> FleetBoardTotals {
    let scored = repos.iter().filter(|repo| repo.score.is_some()).count();
    let scores = repos
        .iter()
        .filter_map(|repo| repo.score)
        .collect::<Vec<_>>();
    let below_threshold = repos
        .iter()
        .filter(|repo| repo.score.is_some_and(|score| score < 65))
        .count();
    let total_hard_findings = repos
        .iter()
        .filter_map(|repo| repo.hard_findings)
        .map(|value| value.max(0) as usize)
        .sum::<usize>();
    let raw = totals.unwrap_or(&Value::Null);

    FleetBoardTotals {
        repo_count: usize_field(raw, "repo_count").unwrap_or(repos.len()),
        audited: usize_field(raw, "audited")
            .or_else(|| usize_field(raw, "scored"))
            .unwrap_or(scored),
        failed: match usize_field(raw, "failed")
            .or_else(|| raw.get("unscored").and_then(Value::as_array).map(Vec::len))
        {
            Some(failed) => failed,
            None => repos.len().saturating_sub(scored),
        },
        min_score: i32_field(raw, "min_score").or_else(|| scores.iter().min().copied()),
        max_score: i32_field(raw, "max_score").or_else(|| scores.iter().max().copied()),
        average_score: f64_field(raw, "average_score").or_else(|| {
            if scores.is_empty() {
                None
            } else {
                Some(scores.iter().map(|score| *score as f64).sum::<f64>() / scores.len() as f64)
            }
        }),
        total_hard_findings: usize_field(raw, "total_hard_findings")
            .or_else(|| usize_field(raw, "total_hard"))
            .unwrap_or(total_hard_findings),
        below_threshold: usize_field(raw, "below_threshold")
            .or_else(|| usize_field(raw, "needs_attention"))
            .unwrap_or(below_threshold),
    }
}

fn normalize_fleet_board_errors(errors: Option<&Value>) -> Vec<FleetBoardError> {
    errors
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|error| {
            Some(FleetBoardError {
                path: string_field(error, "path")?,
                error: string_field(error, "error")?,
            })
        })
        .collect()
}

fn normalize_caps(value: Option<&Value>) -> (Vec<String>, Option<i32>) {
    match value {
        Some(Value::Array(values)) => {
            let caps = values
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            let count = i32::try_from(caps.len()).ok();
            (caps, count)
        }
        Some(Value::Number(number)) => (
            Vec::new(),
            number.as_i64().and_then(|value| i32::try_from(value).ok()),
        ),
        _ => (Vec::new(), None),
    }
}

fn infer_score_freshness(
    score_source: Option<&str>,
    last_commit_epoch: Option<i64>,
    last_tests_epoch: Option<i64>,
) -> String {
    if matches!((last_commit_epoch, last_tests_epoch), (Some(commit), Some(tests)) if commit > tests)
    {
        return "outdated".to_owned();
    }
    match score_source {
        Some("inline") => "fresh".to_owned(),
        Some(_) => "cached".to_owned(),
        None => "unscored".to_owned(),
    }
}

#[cfg(test)]
#[path = "routes_fleet_board_tests.rs"]
mod tests;
