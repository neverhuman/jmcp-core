use super::*;
use chrono::{Duration, Utc};
use jmcp_domain::{
    Approval, ApprovalChallenge, ApprovalChallengeState, ApprovalChannel, AttentionLevel,
    AttentionPacket, CapabilityAuth, CapabilityCard, CapabilityTransport, EscalationRequirement,
    Evidence, HealthLevel, IncidentRecord, IncidentSeverity, IncidentState, InventoryCard,
    InventoryCardKind, JailgunAuthSummary, JailgunRegistration, JailgunRunStateSnapshot, Lease,
    MemoryPromotionState, MemoryRecord, PlanDAG, PlanNode, PlanStatus, PlanStepStatus,
    PromotionDecision, PromotionVerdict, RiskTier, SideEffectClass, ToolCallMode, ToolCallPlan,
    ToolCallStatus, ToolObservation, VoiceCandidate, VoiceRiskLevel, VoiceSession,
    VoiceSessionState, WorkOrder,
};
use serde_json::json;
use std::{fs, path::PathBuf};
use uuid::Uuid;

fn migration_test_anchor() -> chrono::DateTime<Utc> {
    chrono::DateTime::parse_from_rfc3339("2026-06-04T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

fn migration_test_db_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("jmcp-store-{name}-{}.sqlite3", Uuid::new_v4()))
}

fn migration_test_work_order(subject: &str) -> WorkOrder {
    let mut work_order = WorkOrder::submit(subject, "demo", json!({ "subject": subject }));
    work_order.created_at = migration_test_anchor();
    work_order.updated_at = migration_test_anchor();
    work_order
}

#[test]
fn fresh_file_database_applies_sql_migrations() {
    let path = migration_test_db_path("fresh-migrate");
    {
        let store = SqliteStore::open(&path).unwrap();
        for table in [
            "events",
            "work_orders",
            "leases",
            "approvals",
            "approval_challenges",
            "evidence",
            "adapter_health",
            "effect_ledger",
            "control_plane_records",
            "toolplane_records",
            "replay_checkpoints",
        ] {
            let exists: i64 = store
                .conn
                .query_row(
                    "select count(*) from sqlite_master where type = 'table' and name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(exists, 1, "missing migrated table {table}");
        }
    }
    let _ = fs::remove_file(path);
}

#[test]
fn migration_sources_match_durable_sql_files() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let migration_dir = root.join("db/migrations");
    let mut disk_names = fs::read_dir(&migration_dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            (path.extension().and_then(|ext| ext.to_str()) == Some("sql"))
                .then(|| path.file_name().unwrap().to_string_lossy().to_string())
        })
        .collect::<Vec<_>>();
    disk_names.sort();

    let embedded_names = migration_sources()
        .iter()
        .map(|migration| migration.name.to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        disk_names, embedded_names,
        "every db/migrations/*.sql file must be embedded by jmcp-store",
    );

    for migration in migration_sources() {
        let disk_sql = fs::read_to_string(migration_dir.join(migration.name)).unwrap();
        assert_eq!(
            disk_sql, migration.sql,
            "{} drifted from the embedded migration source",
            migration.name,
        );
    }
}

#[test]
fn file_database_reopens_and_replays_persisted_events() {
    let path = migration_test_db_path("persisted-replay");
    let work_order = migration_test_work_order("t/s/persisted");
    let evidence = Evidence {
        kind: "command.digest".to_owned(),
        uri: "sha256:persisted".to_owned(),
        captured_at: migration_test_anchor(),
    };

    {
        let store = SqliteStore::open(&path).unwrap();
        store
            .append_work_order("work_order.submitted", &work_order)
            .unwrap();
        store
            .record_evidence(Some(work_order.id), &evidence)
            .unwrap();
        assert_eq!(store.event_count().unwrap(), 2);
    }

    {
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.event_count().unwrap(), 2);
        let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
        assert_eq!(checkpoint.rebuilt_work_orders, 1);
        let replayed = store
            .get_work_order(work_order.id)
            .unwrap()
            .expect("persisted work order present after reopen");
        assert_eq!(replayed.evidence, vec![evidence]);
    }

    let _ = fs::remove_file(path);
}

#[test]
fn projects_work_orders() {
    let store = SqliteStore::in_memory().unwrap();
    let wo = WorkOrder::submit("t/s/e", "demo", json!({}));
    store
        .append_work_order("work_order.submitted", &wo)
        .unwrap();
    assert_eq!(store.list_work_orders().unwrap().len(), 1);
    assert_eq!(store.events_after(0).unwrap().len(), 1);
}

#[test]
fn projects_runtime_records_and_replays_without_effects() {
    let store = SqliteStore::in_memory().unwrap();
    let wo = WorkOrder::submit("t/s/e", "demo", json!({}));
    let lease = Lease {
        work_order_id: wo.id,
        holder: "adapter".to_owned(),
        expires_at: Utc::now() + Duration::minutes(5),
    };
    let approval = Approval {
        work_order_id: wo.id,
        approver: "user".to_owned(),
        expires_at: Utc::now() + Duration::minutes(5),
        decision: None,
    };
    let challenge = ApprovalChallenge::new(
        wo.id,
        "user",
        ApprovalChannel::Local,
        None,
        None,
        "sha256:test",
        Utc::now() + Duration::minutes(5),
    );
    let evidence = Evidence {
        kind: "command.digest".to_owned(),
        uri: "sha256:test".to_owned(),
        captured_at: Utc::now(),
    };

    store
        .append_work_order("work_order.submitted", &wo)
        .unwrap();
    store.record_lease(&lease).unwrap();
    store.record_approval(&approval).unwrap();
    store.record_approval_challenge(&challenge).unwrap();
    store.record_evidence(Some(wo.id), &evidence).unwrap();

    let mut expected_wo = wo.clone();
    expected_wo.evidence.push(evidence.clone());
    assert_eq!(store.get_work_order(wo.id).unwrap(), Some(expected_wo));
    assert_eq!(
        store.get_approval(wo.id, "user").unwrap(),
        Some(approval.clone())
    );
    assert_eq!(store.list_leases().unwrap(), vec![lease]);
    assert_eq!(store.list_approvals().unwrap(), vec![approval]);
    assert_eq!(
        store
            .approval_challenge_by_token_hash("sha256:test")
            .unwrap(),
        Some(challenge.clone())
    );
    assert_eq!(store.list_approval_challenges().unwrap(), vec![challenge]);
    assert_eq!(store.list_evidence().unwrap(), vec![evidence]);

    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 1);
    assert!(!checkpoint.side_effects_reissued);
    assert_eq!(store.list_replay_checkpoints().unwrap().len(), 1);
    assert_eq!(
        store
            .approval_challenge_by_token_hash("sha256:test")
            .unwrap()
            .unwrap()
            .state,
        ApprovalChallengeState::Pending
    );
}

#[test]
fn projects_control_plane_records_and_replays() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let session = VoiceSession {
        id: Uuid::new_v4(),
        work_order_id: None,
        channel: "voice".to_owned(),
        transcript: "approve the change".to_owned(),
        confidence: 0.99,
        candidate: VoiceCandidate {
            decision: jmcp_domain::ApprovalDecision::Approved,
            risk: VoiceRiskLevel::High,
            confirmation_token: Some("alpha".to_owned()),
        },
        confirmation_evidence: vec![Evidence {
            kind: "voice.transcript".to_owned(),
            uri: "sha256:voice".to_owned(),
            captured_at: anchor,
        }],
        state: VoiceSessionState::Confirmed,
        created_at: anchor,
        updated_at: anchor,
    };
    let packet = AttentionPacket {
        id: Uuid::new_v4(),
        work_order_id: None,
        title: "Action required".to_owned(),
        why_now: "Attention inbox should not be blank".to_owned(),
        alternatives: vec!["defer".to_owned()],
        risk_delta: "medium".to_owned(),
        drill_down: "open the control plane".to_owned(),
        level: AttentionLevel::Page,
        created_at: anchor,
        updated_at: anchor,
    };
    let memory = MemoryRecord {
        id: Uuid::new_v4(),
        lesson: "Keep replay deterministic".to_owned(),
        scope: "project".to_owned(),
        source_evidence: vec![Evidence {
            kind: "note".to_owned(),
            uri: "sha256:memory".to_owned(),
            captured_at: anchor,
        }],
        freshness: "fresh".to_owned(),
        counterexamples: vec!["blank screens".to_owned()],
        poisoning_checks: vec!["verify evidence".to_owned()],
        promotion_policy: "shadow".to_owned(),
        state: MemoryPromotionState::Proposed,
        expires_at: Some(anchor + Duration::days(7)),
        created_at: anchor,
        updated_at: anchor,
    };
    let card = InventoryCard {
        id: Uuid::new_v4(),
        kind: InventoryCardKind::Tool,
        name: "jmcpd.submit".to_owned(),
        owner: "jmcpd".to_owned(),
        allowed_uses: vec!["submit envelopes".to_owned()],
        disallowed_uses: vec!["bypass policy".to_owned()],
        cost: "sqlite writes".to_owned(),
        tests: vec!["smoke".to_owned()],
        safety_case: "gated".to_owned(),
        health: jmcp_domain::HealthLevel::Nominal,
        repo: Some("JMCP".to_owned()),
        provider: Some("jmcpd".to_owned()),
        queue: Some(0),
    };
    let decision = PromotionDecision {
        id: Uuid::new_v4(),
        target_kind: "tool_card".to_owned(),
        target_name: "jmcpd.submit".to_owned(),
        gate: "approval".to_owned(),
        verdict: PromotionVerdict::Promoted,
        verifier: "ops".to_owned(),
        rollback_plan: "disable route".to_owned(),
        evidence_count: 1,
        created_at: anchor,
        decided_at: anchor,
    };
    let incident = IncidentRecord {
        id: Uuid::new_v4(),
        title: "quarantine active".to_owned(),
        severity: IncidentSeverity::Major,
        state: IncidentState::Quarantined,
        quarantine_scope: "adapter".to_owned(),
        containment: "read only".to_owned(),
        related_work_orders: vec![],
        notes: vec!["sample".to_owned()],
        opened_at: anchor,
        updated_at: anchor,
    };

    store.record_voice_session(&session).unwrap();
    store.record_attention_packet(&packet).unwrap();
    store.record_memory_record(&memory).unwrap();
    store.record_inventory_card(&card).unwrap();
    store.record_promotion_decision(&decision).unwrap();
    store.record_incident_record(&incident).unwrap();

    assert_eq!(store.list_voice_sessions().unwrap(), vec![session.clone()]);
    assert_eq!(
        store.list_attention_packets().unwrap(),
        vec![packet.clone()]
    );
    assert_eq!(store.list_memory_records().unwrap(), vec![memory.clone()]);
    assert_eq!(store.list_inventory_cards().unwrap(), vec![card.clone()]);
    assert_eq!(
        store.list_promotion_decisions().unwrap(),
        vec![decision.clone()]
    );
    assert_eq!(
        store.list_incident_records().unwrap(),
        vec![incident.clone()]
    );

    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 0);
    assert_eq!(store.list_voice_sessions().unwrap(), vec![session]);
    assert_eq!(store.list_attention_packets().unwrap(), vec![packet]);
    assert_eq!(store.list_memory_records().unwrap(), vec![memory]);
    assert_eq!(store.list_inventory_cards().unwrap(), vec![card]);
    assert_eq!(store.list_promotion_decisions().unwrap(), vec![decision]);
    assert_eq!(store.list_incident_records().unwrap(), vec![incident]);
}

#[test]
fn projects_toolplane_records_and_replays() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let card = CapabilityCard {
        id: "jeryu.codegraph.query".to_owned(),
        name: "Jeryu Codegraph Query".to_owned(),
        owner: "jeryu".to_owned(),
        provider: "jeryu".to_owned(),
        description: "Read-only codegraph query".to_owned(),
        transport: CapabilityTransport::Rest,
        risk_tier: RiskTier::R0,
        schema: json!({ "question": "string" }),
        cost: "local read".to_owned(),
        latency: "local".to_owned(),
        health: HealthLevel::Nominal,
        auth: CapabilityAuth::LocalConfig,
        side_effects: SideEffectClass::ReadOnly,
        escalation: EscalationRequirement::for_risk(RiskTier::R0),
        examples: Vec::new(),
        source: "unit-test".to_owned(),
        updated_at: anchor,
    };
    let call = ToolCallPlan {
        id: Uuid::new_v4(),
        capability_id: card.id.clone(),
        mode: ToolCallMode::DryRun,
        input: json!({ "question": "what owns dispatch?" }),
        risk_tier: RiskTier::R0,
        requires_approval: false,
        lease_required: false,
        replay_safe: true,
        idempotency_key: Some("test".to_owned()),
        plan_id: Some(Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap()),
        plan_node_id: Some("ask".to_owned()),
        status: ToolCallStatus::DryRunReady,
        created_at: anchor,
    };
    let observation = ToolObservation {
        id: Uuid::new_v4(),
        call_id: call.id,
        capability_id: card.id.clone(),
        mode: ToolCallMode::DryRun,
        status: ToolCallStatus::DryRunReady,
        output: json!({ "dryRun": true }),
        evidence: vec![Evidence {
            kind: "capability.card".to_owned(),
            uri: "jmcp://capability/jeryu.codegraph.query".to_owned(),
            captured_at: anchor,
        }],
        redacted: true,
        replay_safe: true,
        diagnostic_class: None,
        plan_id: Some(Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap()),
        plan_node_id: Some("ask".to_owned()),
        observed_at: anchor,
    };
    let plan = PlanDAG {
        id: Uuid::new_v4(),
        title: "Answer code question".to_owned(),
        objective: "Route to Jeryu".to_owned(),
        status: PlanStatus::Ready,
        risk_tier: RiskTier::R0,
        nodes: vec![PlanNode {
            id: "ask".to_owned(),
            title: "Query Jeryu".to_owned(),
            capability_id: Some(card.id.clone()),
            risk_tier: RiskTier::R0,
            status: PlanStepStatus::Ready,
            requires_approval: false,
            depends_on: Vec::new(),
        }],
        edges: Vec::new(),
        evidence: Vec::new(),
        created_at: anchor,
        updated_at: anchor,
    };

    store.record_capability_card(&card).unwrap();
    store.record_tool_call_plan(&call).unwrap();
    store.record_tool_observation(&observation).unwrap();
    store.record_plan_dag(&plan).unwrap();

    assert_eq!(store.list_capability_cards().unwrap(), vec![card.clone()]);
    assert_eq!(
        store.get_capability_card("jeryu.codegraph.query").unwrap(),
        Some(card.clone())
    );
    assert_eq!(store.list_tool_call_plans().unwrap(), vec![call.clone()]);
    assert_eq!(
        store.list_tool_observations().unwrap(),
        vec![observation.clone()]
    );
    assert_eq!(store.list_plan_dags().unwrap(), vec![plan.clone()]);

    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 0);
    assert_eq!(store.list_capability_cards().unwrap(), vec![card]);
    assert_eq!(store.list_tool_call_plans().unwrap(), vec![call]);
    assert_eq!(store.list_tool_observations().unwrap(), vec![observation]);
    assert_eq!(store.list_plan_dags().unwrap(), vec![plan]);
}

#[test]
fn persists_jailgun_registration_without_token_material() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = chrono::DateTime::parse_from_rfc3339("2026-06-04T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let registration = JailgunRegistration {
        id: JailgunRegistration::record_id(),
        endpoint: "http://127.0.0.1:8787".to_owned(),
        allowed_url_patterns: vec!["http://127.0.0.1:8787".to_owned()],
        token_present: true,
        mcp_reachable: true,
        auth_summary: JailgunAuthSummary::default(),
        run_state: JailgunRunStateSnapshot {
            running: 1,
            latest_run_id: Some("run-1".to_owned()),
            degraded_mode: false,
            summary_source: "mcp".to_owned(),
        },
        last_checked_at: anchor,
        last_error: None,
        updated_at: anchor,
    };

    store.record_jailgun_registration(&registration).unwrap();

    assert_eq!(
        store.jailgun_registration().unwrap(),
        Some(registration.clone())
    );
    let events = store.events_after(0).unwrap();
    let encoded = serde_json::to_string(&events).unwrap();
    assert!(encoded.contains("tokenPresent"));
    assert!(!encoded.contains("super-secret-token"));

    store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(store.jailgun_registration().unwrap(), Some(registration));
}
