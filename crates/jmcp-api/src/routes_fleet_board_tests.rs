use super::*;
use std::fs;

#[test]
fn fleet_board_degraded_payload_is_empty_and_valid() {
    let board = degraded_fleet_board("missing".to_owned());

    assert_eq!(board.schema, "fleet-board.schema.md");
    assert!(board.repos.is_empty());
    assert_eq!(board.totals.repo_count, 0);
}

#[test]
fn fleet_board_parses_compat_live_shape_and_totals_aliases() {
    let board = parse_fleet_board_text(
        r#"{
          "generated_at_note": "cache-sourced live board",
          "schema": "fleet-board.schema.md",
          "repos": [
            {
              "name": "jeryu",
              "path": "/tmp/missing-jeryu",
              "branch": "main",
              "host": "forge",
              "dirty": 2,
              "last_commit_sha": "87e4ca9",
              "last_commit_when": "4 hours ago",
              "version": "4.0.0",
              "ci_configured": true,
              "score": 64,
              "raw": null,
              "caps": 3,
              "hard_findings": 29,
              "hl_level": "HL0",
              "score_source": "fleet-jeryu.json"
            },
            {
              "name": "jmcp",
              "path": "/tmp/missing-jmcp",
              "ci_configured": true,
              "score": null,
              "hard_findings": null,
              "score_source": null
            }
          ],
          "totals": {
            "repo_count": 2,
            "scored": 1,
            "clean": 0,
            "needs_attention": 1,
            "total_hard": 29,
            "unscored": ["jmcp"]
          }
        }"#,
    )
    .unwrap();

    assert_eq!(board.repos.len(), 2);
    assert_eq!(board.repos[0].dirty, Some(2));
    assert_eq!(board.repos[0].dirty_files, Some(2));
    assert_eq!(board.repos[0].last_commit_sha.as_deref(), Some("87e4ca9"));
    assert_eq!(board.repos[0].caps_count, Some(3));
    assert_eq!(board.repos[0].score_freshness, "cached");
    assert_eq!(board.totals.audited, 1);
    assert_eq!(board.totals.failed, 1);
    assert_eq!(board.totals.total_hard_findings, 29);
    assert_eq!(board.totals.below_threshold, 1);
}

#[test]
fn fleet_board_parses_v2_rows_with_fresh_cached_and_outdated_freshness() {
    let board = parse_fleet_board_text(
        r#"{
          "generated_at_note": "v2",
          "schema": "fleet-board.schema.md",
          "repos": [
            {
              "name": "jankurai",
              "path": "/tmp/missing-jankurai",
              "score": 96,
              "raw": 96,
              "caps": ["license", "generated-zone"],
              "hard_findings": 0,
              "hl_level": "HL3",
              "version": "1.6.10",
              "branch": "main",
              "head_sha": "760335d3d2c0",
              "dirty_files": 0,
              "last_commit_epoch": 200,
              "last_binary_epoch": 190,
              "last_tests_epoch": 195,
              "host": "forge",
              "ci_configured": true,
              "score_freshness": "fresh"
            },
            {
              "name": "cached",
              "path": "/tmp/missing-cached",
              "score": 80,
              "score_source": "fleet-cached.json",
              "ci_configured": false
            },
            {
              "name": "outdated",
              "path": "/tmp/missing-outdated",
              "score": 80,
              "score_source": "inline",
              "last_commit_epoch": 300,
              "last_tests_epoch": 100,
              "ci_configured": true
            }
          ],
          "totals": {
            "repo_count": 3,
            "audited": 3,
            "failed": 0,
            "min_score": 80,
            "max_score": 96,
            "average_score": 85.33,
            "total_hard_findings": 0,
            "below_threshold": 0
          }
        }"#,
    )
    .unwrap();

    let fresh = &board.repos[0];
    assert_eq!(fresh.caps, vec!["license", "generated-zone"]);
    assert_eq!(fresh.caps_count, Some(2));
    assert_eq!(fresh.head_sha.as_deref(), Some("760335d3d2c0"));
    assert_eq!(fresh.last_binary_epoch, Some(190));
    assert_eq!(fresh.score_freshness, "fresh");
    assert!(fresh.main_ci_age_seconds.is_some());

    assert_eq!(board.repos[1].score_freshness, "cached");
    assert_eq!(board.repos[2].score_freshness, "outdated");
}

#[test]
fn fleet_board_read_degraded_handles_missing_and_malformed_files() {
    let missing_path =
        std::env::temp_dir().join(format!("jmcp-missing-fleet-board-{}.json", now_epoch()));
    let missing = read_fleet_board_at(&missing_path);
    assert!(missing
        .generated_at_note
        .contains("fleet board unavailable"));
    assert!(missing.repos.is_empty());

    let malformed_path =
        std::env::temp_dir().join(format!("jmcp-malformed-fleet-board-{}.json", now_epoch()));
    fs::write(&malformed_path, "{").unwrap();
    let malformed = read_fleet_board_at(&malformed_path);
    let _ = fs::remove_file(&malformed_path);
    assert!(malformed
        .generated_at_note
        .contains("fleet board unavailable"));
    assert!(malformed.repos.is_empty());
}
