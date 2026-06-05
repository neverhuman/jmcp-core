use chrono::Utc;

use crate::query::{Lens, Scope};
use crate::snapshot::FabricSnapshot;
use crate::sources::degraded_item;
use crate::sources::fleet_board::parse_fleet_board;

#[test]
fn lens_parses_synonyms() {
    assert_eq!(Lens::parse("attention"), Some(Lens::Attention));
    assert_eq!(Lens::parse("BOTTLENECKS"), Some(Lens::Slowness));
    assert_eq!(Lens::parse("redundancy"), None);
    assert_eq!(Lens::parse("failed"), Some(Lens::Failures));
}

#[test]
fn scope_parses_kinded_forms() {
    assert_eq!(Scope::parse("global"), Scope::Global);
    assert_eq!(Scope::parse(""), Scope::Global);
    assert_eq!(Scope::parse("repo:Jankurai"), Scope::Repo("Jankurai".to_owned()));
    assert_eq!(Scope::parse("backend:jekko"), Scope::Backend("jekko".to_owned()));
    assert_eq!(Scope::parse("provider:jailgun"), Scope::Backend("jailgun".to_owned()));
    assert_eq!(Scope::parse("nonsense"), Scope::Global);
}

#[test]
fn fleet_board_parses_subset_and_tolerates_missing_fields() {
    let text = r#"{
        "repos": [
            { "name": "echoforge", "score": 70, "hard_findings": 0, "ci_configured": true,
              "main_ci_age_seconds": 7200, "top_tool_opportunities": ["a", "b"] },
            { "name": "minimal" }
        ]
    }"#;
    let board = parse_fleet_board(text).expect("parse");
    assert_eq!(board.repos.len(), 2);
    assert_eq!(board.repos[0].name, "echoforge");
    assert_eq!(board.repos[0].score, Some(70));
    assert_eq!(board.repos[0].top_tool_opportunities.len(), 2);
    // Missing fields default cleanly.
    assert_eq!(board.repos[1].score, None);
    assert!(!board.repos[1].ci_configured);
    assert!(board.repos[1].top_findings.is_empty());
}

#[test]
fn degraded_item_is_marked_and_low_score() {
    let item = degraded_item("repos", "file missing", Utc::now());
    assert_eq!(item.card.kind, "degraded");
    assert_eq!(item.score, 0.0);
    assert_eq!(item.domain, "repos");
    assert!(item.headline.contains("file missing"));
}

#[test]
fn empty_snapshot_is_stale_marked() {
    let snap = FabricSnapshot::empty(Utc::now());
    assert_eq!(snap.generation, -1);
    assert!(snap.domains.is_empty());
    assert!(snap.top_priorities.is_empty());
}

#[tokio::test]
async fn refresh_builds_catalog_against_real_state() {
    use jmcp_app::AppState;
    use jmcp_store::SqliteStore;

    let state = AppState::new(SqliteStore::in_memory().expect("in-memory store"));
    let snapshot = crate::refresh(state).await;

    assert!(!snapshot.catalog.is_empty(), "catalog lists registered subjects");
    // A fresh store has no agent sessions: the agents domain is present but empty,
    // and emits no degraded marker (it reads in-process state, not a backend).
    let agents = snapshot.domains.get("agents");
    assert_eq!(agents.map(Vec::len), Some(0));
    assert!(snapshot.degraded.iter().all(|d| d.domain != "agents"));
}
