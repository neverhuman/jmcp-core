#[path = "control_plane_report_activity.rs"]
mod activity;
#[path = "control_plane_helpers.rs"]
pub(crate) mod helpers;
#[path = "control_plane_report_meta.rs"]
mod meta;
#[path = "control_plane_report_repos.rs"]
mod repos;

use chrono::Utc;
use jmcp_domain::{
    ControlPlaneEventBusStatus, ControlPlaneSummary, HealthLevel, PersistencePolicyStatus,
};

use crate::{AppResult, AppState};

use activity::{audit_lane_statuses, workcell_statuses};
use meta::{session_streams, version_automation_status};
use repos::{registered_repos, repo_statuses};

impl AppState {
    pub fn control_plane_summary(&self) -> AppResult<ControlPlaneSummary> {
        let generated_at = Utc::now();
        let work_orders = self.list_work_orders()?;
        let evidence = self.list_evidence()?;
        let inventory = self.inventory_cards()?;
        let incidents = self.incident_records()?;
        let event_watermark = self.event_watermark()?;
        let repos = registered_repos(&work_orders, &inventory, &incidents);
        let active_workcells = workcell_statuses(&work_orders, generated_at);
        let audit_lanes =
            audit_lane_statuses(&repos, &work_orders, &evidence, &incidents, generated_at);
        let repo_statuses = repo_statuses(
            &repos,
            &work_orders,
            &evidence,
            &active_workcells,
            &audit_lanes,
            generated_at,
        );
        let finding_count = audit_lanes
            .iter()
            .filter(|lane| lane.health != HealthLevel::Nominal)
            .count();

        Ok(ControlPlaneSummary {
            generated_at,
            event_watermark,
            event_bus: ControlPlaneEventBusStatus {
                append_only: true,
                stream_url: "/events".to_owned(),
                sources: vec![
                    "runnerd".to_owned(),
                    "agent_sessions".to_owned(),
                    "ci_lanes".to_owned(),
                    "audit_lanes".to_owned(),
                ],
            },
            repos: repo_statuses,
            active_workcells,
            audit_lanes,
            policy: PersistencePolicyStatus {
                sandbox_required: true,
                direct_persistence_allowed: false,
                pr_export_required: true,
                pty_default: "disabled_unless_interactive".to_owned(),
                finding_count,
            },
            versioning: version_automation_status(env!("CARGO_PKG_VERSION"), &work_orders),
            streams: session_streams(),
        })
    }
}
