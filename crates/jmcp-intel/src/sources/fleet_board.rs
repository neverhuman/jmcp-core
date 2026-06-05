//! A slim, read-only reader for the fleet-board file the jankurai fleet scan writes
//! to `$HOME/.jankurai/fleet-board.json`. We deserialize only the fields the intel
//! sources need, with `#[serde(default)]` throughout so we tolerate schema drift and
//! never depend on (or collide with) the richer `jmcp-api` reader.

use std::path::PathBuf;

use serde::Deserialize;

/// One repo row from the fleet board (subset of fields).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct FleetRepo {
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
    pub score: Option<i64>,
    pub hard_findings: Option<i64>,
    pub score_freshness: Option<String>,
    pub ci_configured: bool,
    pub main_ci_age_seconds: Option<i64>,
    pub dirty_files: Option<i64>,
    pub last_commit_epoch: Option<i64>,
    pub jeryu_gate: Option<String>,
    pub top_findings: Vec<String>,
    pub top_tool_opportunities: Vec<String>,
    pub active_runner_count: Option<i64>,
}

/// The fleet board document (we only read `repos`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct FleetBoard {
    pub repos: Vec<FleetRepo>,
}

/// `$HOME/.jankurai/fleet-board.json`, matching `jmcp-api`'s resolution.
pub fn fleet_board_path() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".jankurai/fleet-board.json");
    }
    PathBuf::from(".jankurai/fleet-board.json")
}

/// Read + parse the fleet board. Returns the board plus an optional degraded
/// reason (file missing / unparseable) so the caller can emit one marker item.
pub fn read_fleet_board() -> (FleetBoard, Option<String>) {
    let path = fleet_board_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_fleet_board(&text)
            .map(|board| (board, None))
            .unwrap_or_else(|err| {
                (FleetBoard::default(), Some(format!("{}: {err}", path.display())))
            }),
        Err(err) => (FleetBoard::default(), Some(format!("{}: {err}", path.display()))),
    }
}

/// Parse fleet-board JSON text (exposed for tests).
pub fn parse_fleet_board(text: &str) -> Result<FleetBoard, String> {
    serde_json::from_str::<FleetBoard>(text).map_err(|err| err.to_string())
}
