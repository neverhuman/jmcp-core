use crate::routes_fleet_board::FleetBoardArtifactState;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(crate) fn fleet_board_path() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".jankurai/fleet-board.json");
    }
    PathBuf::from(".jankurai/fleet-board.json")
}

pub(crate) fn artifact_state_for(
    home: Option<&Path>,
    repo_name: &str,
    sha: Option<&str>,
) -> FleetBoardArtifactState {
    let Some(home) = home else {
        return artifact_state_unobserved(sha);
    };
    let Some(sha) = sha.filter(|sha| !sha.is_empty()) else {
        return artifact_state_unobserved(None);
    };
    let receipts_root = home.join(".local/share/jeryu/signrail/receipts");
    let releases_root = home.join(".local/share/jeryu/signrail/releases");
    let evidence_root = home.join(".local/share/jeryu/deploy-evidence");
    let local = state_from_bool(receipt_present(&receipts_root, repo_name, sha, "local"));
    let dev_canary = state_from_bool(receipt_present(
        &receipts_root,
        repo_name,
        sha,
        "dev-canary",
    ));
    let prod = state_from_bool(receipt_present(&receipts_root, repo_name, sha, "prod"));
    let release = state_from_bool(release_present(&releases_root, repo_name, sha));
    let promote = state_from_bool(telemetry_present(&evidence_root, repo_name, sha));
    FleetBoardArtifactState {
        local,
        dev_canary,
        prod,
        release,
        promote,
        latest_sha: Some(sha.to_owned()),
    }
}

pub(crate) fn artifact_state_unobserved(sha: Option<&str>) -> FleetBoardArtifactState {
    FleetBoardArtifactState {
        local: "unobserved".to_owned(),
        dev_canary: "unobserved".to_owned(),
        prod: "unobserved".to_owned(),
        release: "unobserved".to_owned(),
        promote: "unobserved".to_owned(),
        latest_sha: sha.map(ToOwned::to_owned),
    }
}

pub(crate) fn jeryu_gate_for(
    home: Option<&Path>,
    repo_name: &str,
    sha: Option<&str>,
    artifact_state: &FleetBoardArtifactState,
) -> String {
    let Some(home) = home else {
        return "unobserved".to_owned();
    };
    let Some(sha) = sha.filter(|sha| !sha.is_empty()) else {
        return "unobserved".to_owned();
    };
    if ["local", "dev_canary", "prod"]
        .iter()
        .any(|field| artifact_receipt_value(artifact_state, field) != "present")
    {
        return "missing-receipts".to_owned();
    }
    if artifact_state.release != "present" {
        return "missing-release".to_owned();
    }
    if !telemetry_present(
        &home.join(".local/share/jeryu/deploy-evidence"),
        repo_name,
        sha,
    ) {
        return "missing-telemetry".to_owned();
    }
    "green".to_owned()
}

pub(crate) fn state_from_bool(value: bool) -> String {
    if value {
        "present".to_owned()
    } else {
        "missing".to_owned()
    }
}

pub(crate) fn receipt_present(root: &Path, repo_name: &str, sha: &str, stage: &str) -> bool {
    evidence_file_present(root, repo_name, sha, &format!("-{stage}.json"))
}

pub(crate) fn release_present(root: &Path, repo_name: &str, sha: &str) -> bool {
    evidence_file_present(root, repo_name, sha, ".json")
}

fn artifact_receipt_value<'a>(artifact_state: &'a FleetBoardArtifactState, field: &str) -> &'a str {
    match field {
        "local" => &artifact_state.local,
        "dev_canary" => &artifact_state.dev_canary,
        "prod" => &artifact_state.prod,
        _ => "missing",
    }
}

fn evidence_file_present(root: &Path, repo_name: &str, sha: &str, suffix: &str) -> bool {
    repo_key_candidates(repo_name).into_iter().any(|key| {
        let exact = root.join(format!("neverhuman_{key}@{sha}{suffix}"));
        if exact.is_file() {
            return true;
        }
        fs::read_dir(root).is_ok_and(|entries| {
            let prefix = format!("neverhuman_{key}@{sha}");
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&prefix) && name.ends_with(suffix))
            })
        })
    })
}

pub(crate) fn telemetry_present(root: &Path, repo_name: &str, sha: &str) -> bool {
    repo_key_candidates(repo_name).into_iter().any(|repo| {
        let repo_root = root.join(format!("jeryu__{repo}"));
        let evidence_dir = if repo_root.join(sha).is_dir() {
            Some(repo_root.join(sha))
        } else {
            fs::read_dir(&repo_root).ok().and_then(|entries| {
                entries.flatten().map(|entry| entry.path()).find(|path| {
                    path.is_dir()
                        && path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(|name| name.starts_with(sha))
                })
            })
        };
        evidence_dir.is_some_and(|dir| {
            [1, 5, 25, 50, 100].iter().all(|ring| {
                dir.join(format!("telemetry-ring-{ring}.raw.json"))
                    .is_file()
            })
        })
    })
}

pub(crate) fn repo_key_candidates(repo_name: &str) -> Vec<String> {
    let trimmed = repo_name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let mut candidates = vec![trimmed.to_owned(), lower.clone()];
    match lower.as_str() {
        "jmcp" => candidates.push("JMCP".to_owned()),
        "openqg" => candidates.push("OpenQG".to_owned()),
        "redlinedb" => candidates.push("RedlineDB".to_owned()),
        _ => {}
    }
    candidates.sort();
    candidates.dedup();
    candidates
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub(crate) fn now_epoch() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(_) => 0,
    }
}

pub(crate) fn newest_mtime_epoch(path: &Path) -> Option<i64> {
    let mut newest = fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok();
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let modified = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok();
            if modified > newest {
                newest = modified;
            }
        }
    }
    newest
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
}

pub(crate) fn git_dirty_count(path: &Path) -> Option<usize> {
    git_output(path, &["status", "--porcelain=v1"]).map(|output| {
        output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count()
    })
}

pub(crate) fn git_output(path: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub(crate) fn string_field(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(ToOwned::to_owned)
}

pub(crate) fn optional_string_field(value: &Value, key: &str) -> Option<String> {
    string_field(value, key)
}

pub(crate) fn string_array_field(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

pub(crate) fn bool_field(value: &Value, key: &str) -> Option<bool> {
    value.get(key)?.as_bool()
}

pub(crate) fn i32_field(value: &Value, key: &str) -> Option<i32> {
    value
        .get(key)?
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
}

pub(crate) fn i64_field(value: &Value, key: &str) -> Option<i64> {
    value.get(key)?.as_i64()
}

pub(crate) fn usize_field(value: &Value, key: &str) -> Option<usize> {
    value
        .get(key)?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
}

pub(crate) fn f64_field(value: &Value, key: &str) -> Option<f64> {
    value.get(key)?.as_f64()
}

#[derive(Debug, Clone)]
pub(crate) struct RunnerSnapshot {
    pub(crate) active_count: usize,
    pub(crate) busy: bool,
    pub(crate) hint: Option<String>,
}

impl RunnerSnapshot {
    pub(crate) fn from_home(home: Option<&Path>) -> Self {
        let root = match home {
            Some(home) => home.join("actions-runners"),
            None => {
                return Self {
                    active_count: 0,
                    busy: false,
                    hint: Some("runner root unobserved".to_owned()),
                }
            }
        };
        let mut active_count = 0;
        let mut busy_count = 0;
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let runner_root = entry.path();
                if runner_root.join(".runner").is_file() {
                    active_count += 1;
                    if workdir_recent(&runner_root.join("_work"), Duration::from_secs(60 * 60)) {
                        busy_count += 1;
                    }
                }
            }
        }
        Self {
            active_count,
            busy: busy_count > 0,
            hint: Some(format!(
                "{active_count} local runners, {busy_count} recently busy"
            )),
        }
    }
}

fn workdir_recent(path: &Path, window: Duration) -> bool {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age <= window)
}
