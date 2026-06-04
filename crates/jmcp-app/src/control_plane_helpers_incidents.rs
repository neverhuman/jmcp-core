use jmcp_domain::{IncidentRecord, IncidentState};
use uuid::Uuid;

pub(crate) fn incident_is_open(incident: &IncidentRecord) -> bool {
    !matches!(
        incident.state,
        IncidentState::Mitigated | IncidentState::Closed
    )
}

pub(crate) fn incident_text(incident: &IncidentRecord) -> String {
    format!(
        "{} {} {} {} {}",
        incident.title,
        incident.quarantine_scope,
        incident.containment,
        incident.notes.join(" "),
        incident
            .related_work_orders
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    )
}

pub(crate) fn mentions_repo(text: &str, repo: &str) -> bool {
    text.to_lowercase().contains(&repo.to_lowercase())
}

pub(crate) fn rerun_command(repo: &str) -> String {
    match repo {
        "JMCP" => "just jankurai-local".to_owned(),
        "Jankurai" => "just score".to_owned(),
        _ => "just jankurai-local".to_owned(),
    }
}
