//! jnoccio-ROUTER `worker_run` autonomous-worker integration.
//!
//! Drives the jnoccio-router MCP `worker_run` tool over JSON-RPC 2.0 (`POST
//! {JNOCCIO_BASE_URL}/mcp`): the router spawns an autonomous Jekko worker that
//! reads/edits a repo and reports the concrete file changes, commands run, and
//! failures it produced. The structured result is normalized into the same
//! [`JekkoRunOutcome`] shape the fusion-chat path emits so the adapter's
//! work-order -> evidence mapping is unchanged.
//!
//! The wire payload is handled through explicit typed branches: a thin or
//! malformed router response maps to a deterministic thin-response branch, while a
//! structured response is parsed field-by-field. Failures are fail-closed: an
//! unreachable router, an error body, or a detached run that never settles
//! returns an error, never a silent empty result. The bearer token is read from
//! `JNOCCIO_API_KEY` and is never logged.

use crate::{HttpJekkoClient, JekkoRunOutcome, JekkoRunRequest};
use anyhow::Result;
use serde_json::json;
use std::time::Duration;

#[path = "worker_run_mapping.rs"]
mod mapping;
#[path = "worker_run_rpc.rs"]
mod rpc;

pub use mapping::map_worker_outcome;
use mapping::{job_id_of, status_of};
use rpc::call_tool;

/// Wall-clock budget handed to the router for the autonomous run, in ms.
const WORKER_TIMEOUT_MS: u64 = 120_000;
/// Maximum number of `job_result` polls before a still-running detached run is
/// declared fail-closed. Bounded so the call can never hang indefinitely.
const MAX_DETACHED_POLLS: usize = 3;
/// Delay between detached `job_result` polls.
const DETACHED_POLL_DELAY: Duration = Duration::from_millis(500);

/// Drive the router's `worker_run` tool and normalize its result.
///
/// On a `running` status with a `job_id` the run is detached; we poll
/// `job_result` a bounded number of times and fail closed if it never settles.
pub(crate) async fn run_worker(
    client: &HttpJekkoClient,
    request: JekkoRunRequest,
) -> Result<JekkoRunOutcome> {
    let arguments = json!({
        "task": request.prompt,
        "repo_root": request.cwd,
        "timeout_ms": WORKER_TIMEOUT_MS,
    });
    let structured = call_tool(client, "worker_run", arguments).await?;

    // Detached run: any non-terminal status (running/queued/pending) means the
    // run is still in flight, so poll job_result a bounded number of times
    // before failing closed.
    if !is_terminal(status_of(&structured)) {
        if let Some(job_id) = job_id_of(&structured) {
            return poll_detached(client, &job_id).await;
        }
    }
    Ok(map_worker_outcome(&structured))
}

/// Whether a `status` is a settled outcome. An absent or non-terminal status
/// (e.g. `running`, `queued`, `pending`) is treated as still in flight.
fn is_terminal(status: Option<&str>) -> bool {
    matches!(
        status,
        Some("succeeded" | "failed" | "error" | "cancelled" | "timeout")
    )
}

/// Poll `job_result` for a detached run up to [`MAX_DETACHED_POLLS`] times. If
/// it settles to a terminal status, map it; otherwise fail closed.
async fn poll_detached(client: &HttpJekkoClient, job_id: &str) -> Result<JekkoRunOutcome> {
    for _ in 0..MAX_DETACHED_POLLS {
        tokio::time::sleep(DETACHED_POLL_DELAY).await;
        let structured = call_tool(client, "job_result", json!({ "job_id": job_id })).await?;
        if is_terminal(status_of(&structured)) {
            return Ok(map_worker_outcome(&structured));
        }
    }
    anyhow::bail!("jekko worker_run still running (detached)")
}

#[cfg(test)]
#[path = "worker_run_tests.rs"]
mod tests;
