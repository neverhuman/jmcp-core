use jmcp_domain::{SessionStreamStatus, VersionAutomationStatus, WorkOrder};

pub(super) fn version_automation_status(
    current: &str,
    work_orders: &[WorkOrder],
) -> VersionAutomationStatus {
    let impact = commit_impact(work_orders);
    let recommended = bump_version(current, impact);
    let reason = match impact {
        "major" => "Breaking or release-impact metadata was observed.".to_owned(),
        "minor" => "Feature, adapter, API, or control-plane work was observed.".to_owned(),
        _ => "Patch-safe evidence or maintenance work was observed.".to_owned(),
    };

    VersionAutomationStatus {
        current: current.to_owned(),
        recommended,
        impact: impact.to_owned(),
        reason,
        release_compatible: impact != "major",
        rollback_compatible: true,
    }
}

fn commit_impact(work_orders: &[WorkOrder]) -> &'static str {
    let mut saw_minor = false;
    for work_order in work_orders {
        let text = format!(
            "{} {}",
            work_order.task.kind.to_lowercase(),
            work_order.task.payload
        );
        if text.contains("breaking") || text.contains("\"impact\":\"major\"") {
            return "major";
        }
        if text.contains("adapter")
            || text.contains("api")
            || text.contains("control-plane")
            || text.contains("feature")
        {
            saw_minor = true;
        }
    }
    if saw_minor {
        "minor"
    } else {
        "patch"
    }
}

fn bump_version(current: &str, impact: &str) -> String {
    let mut parts = current
        .split('.')
        .filter_map(|part| part.parse::<u64>().ok());
    let major = next_version_part(&mut parts);
    let minor = next_version_part(&mut parts);
    let patch = next_version_part(&mut parts);
    match impact {
        "major" => format!("{}.0.0", major + 1),
        "minor" => format!("{major}.{}.0", minor + 1),
        _ => format!("{major}.{minor}.{}", patch + 1),
    }
}

fn next_version_part(parts: &mut impl Iterator<Item = u64>) -> u64 {
    match parts.next() {
        Some(part) => part,
        None => 0,
    }
}

pub(super) fn session_streams() -> Vec<SessionStreamStatus> {
    vec![
        SessionStreamStatus {
            name: "events".to_owned(),
            url: "/events".to_owned(),
            stdout_stderr: false,
            pty_input: false,
            interactive_only: false,
        },
        SessionStreamStatus {
            name: "work-orders".to_owned(),
            url: "/work-orders".to_owned(),
            stdout_stderr: false,
            pty_input: false,
            interactive_only: false,
        },
        SessionStreamStatus {
            name: "voice-sessions".to_owned(),
            url: "/voice-sessions".to_owned(),
            stdout_stderr: false,
            pty_input: false,
            interactive_only: false,
        },
    ]
}
