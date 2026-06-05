use super::*;
use chrono::{Duration, Utc};
use jmcp_domain::{
    AdapterHealth, Approval, ApprovalChallenge, ApprovalChallengeState, ApprovalChannel, AskKind,
    AskRequest, AskResponse, AskRoute, AttentionLevel, AttentionPacket, CapabilityAuth,
    CapabilityCard, CapabilityTransport, DatasetManifest, EscalationPacket, EscalationRequirement,
    Evidence, FineTuneAdapterKind, FineTuneCandidate, HealthLevel, IncidentRecord,
    IncidentSeverity, IncidentState, InventoryCard, InventoryCardKind, JailgunAuthSummary,
    JailgunRegistration, JailgunRunStateSnapshot, Lease, MemoryPromotionState, MemoryQuery,
    MemoryRecord, PlanDAG, PlanNode, PlanStatus, PlanStepStatus, ProcessObservation, ProcessStatus,
    PromotionDecision, PromotionVerdict, RiskTier, SideEffectClass, ToolCallMode, ToolCallPlan,
    ToolCallStatus, ToolObservation, VoiceCandidate, VoiceLexiconEntry, VoiceRiskLevel,
    VoiceSession, VoiceSessionState, VoiceTurnRecord, WorkOrder,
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
            "schema_migrations",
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
fn projection_records_are_keyed_by_kind_and_id() {
    let store = SqliteStore::in_memory().unwrap();
    let shared_id = Uuid::new_v4();
    let updated_at = migration_test_anchor().to_rfc3339();

    store
        .record_control_plane(
            "voice_session",
            "voice.session.recorded",
            &json!({
                "id": shared_id,
                "updatedAt": updated_at,
                "kind": "voice"
            }),
        )
        .unwrap();
    store
        .record_control_plane(
            "inventory_card",
            "inventory.card.recorded",
            &json!({
                "id": shared_id,
                "updatedAt": updated_at,
                "kind": "inventory"
            }),
        )
        .unwrap();
    store
        .record_toolplane(
            "tool_call_plan",
            "tool.call.planned",
            &shared_id.to_string(),
            &json!({
                "id": shared_id,
                "updatedAt": updated_at,
                "kind": "plan"
            }),
        )
        .unwrap();
    store
        .record_toolplane(
            "tool_observation",
            "tool.observation.recorded",
            &shared_id.to_string(),
            &json!({
                "id": shared_id,
                "observedAt": updated_at,
                "kind": "observation"
            }),
        )
        .unwrap();

    let control_rows: i64 = store
        .conn
        .query_row(
            "select count(*) from control_plane_records where json_extract(data, '$.id') = ?1",
            [shared_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let tool_rows: i64 = store
        .conn
        .query_row(
            "select count(*) from toolplane_records where json_extract(data, '$.id') = ?1",
            [shared_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(control_rows, 2);
    assert_eq!(tool_rows, 2);

    let stored_control_ids = store
        .conn
        .prepare("select id from control_plane_records order by kind")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        stored_control_ids,
        vec![
            format!("inventory_card:{shared_id}"),
            format!("voice_session:{shared_id}")
        ]
    );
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

#[test]
fn voice_and_finetune_records_replay_from_events() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = migration_test_anchor();
    let turn = VoiceTurnRecord {
        id: Uuid::new_v4(),
        transcript: "Ask Jeryu about code".to_owned(),
        corrected_transcript: None,
        subject: Some("repo:jmcp".to_owned()),
        route: "jeryu.codegraph.query".to_owned(),
        answer: "routed".to_owned(),
        ask_response_id: None,
        raw_audio_hash: None,
        audio_opt_in: false,
        labels: vec!["route".to_owned()],
        latency_ms: 12,
        outcome: "answered".to_owned(),
        created_at: anchor,
        updated_at: anchor,
    };
    let lexicon = VoiceLexiconEntry {
        id: Uuid::new_v4(),
        term: "Jankurai".to_owned(),
        aliases: vec!["jank-yu-rai".to_owned()],
        pronunciations: Vec::new(),
        prompt_hint: "Preserve the project term Jankurai exactly.".to_owned(),
        weight: 1.0,
        updated_at: anchor,
    };
    let candidate = FineTuneCandidate {
        id: Uuid::new_v4(),
        source_turn_id: Some(turn.id),
        adapter_kind: FineTuneAdapterKind::ReasonerRouting,
        input: json!({ "utterance": turn.transcript }),
        output: json!({ "route": turn.route }),
        labels: vec!["route".to_owned()],
        consent: true,
        created_at: anchor,
    };
    let manifest = DatasetManifest {
        id: Uuid::new_v4(),
        adapter_kind: FineTuneAdapterKind::ReasonerRouting,
        split_strategy: "recording_session".to_owned(),
        train_count: 1,
        dev_count: 0,
        test_count: 0,
        benchmark_minutes: Some(20.0),
        export_uri: "$XDG_DATA_HOME/jmcp/finetune/reasoner.jsonl".to_owned(),
        created_at: anchor,
    };

    store.record_voice_turn_record(&turn).unwrap();
    store.record_voice_lexicon_entry(&lexicon).unwrap();
    store.record_fine_tune_candidate(&candidate).unwrap();
    store.record_dataset_manifest(&manifest).unwrap();

    assert_eq!(store.list_voice_turn_records().unwrap(), vec![turn.clone()]);
    assert_eq!(
        store.list_voice_lexicon_entries().unwrap(),
        vec![lexicon.clone()]
    );
    assert_eq!(
        store.list_fine_tune_candidates().unwrap(),
        vec![candidate.clone()]
    );
    assert_eq!(
        store.list_dataset_manifests().unwrap(),
        vec![manifest.clone()]
    );

    store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(store.list_voice_turn_records().unwrap(), vec![turn]);
    assert_eq!(store.list_voice_lexicon_entries().unwrap(), vec![lexicon]);
    assert_eq!(store.list_fine_tune_candidates().unwrap(), vec![candidate]);
    assert_eq!(store.list_dataset_manifests().unwrap(), vec![manifest]);
}

// ---------------------------------------------------------------------------
// adapter.health: live projection dedups by name (latest checked_at wins) and
// replay reconstructs the same single row.
// ---------------------------------------------------------------------------

#[test]
fn adapter_health_dedups_by_name_and_replays_identically() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let earlier = AdapterHealth {
        name: "jeryu".to_owned(),
        health: HealthLevel::Watch,
        endpoint: Some("http://127.0.0.1:18877".to_owned()),
        detail: "warming up".to_owned(),
        checked_at: anchor,
    };
    // Same name, later checked_at and a fresher health level.
    let later = AdapterHealth {
        name: "jeryu".to_owned(),
        health: HealthLevel::Nominal,
        endpoint: Some("http://127.0.0.1:18877".to_owned()),
        detail: "reachable".to_owned(),
        checked_at: anchor + Duration::minutes(5),
    };

    store.record_adapter_health(&earlier).unwrap();
    store.record_adapter_health(&later).unwrap();

    // The projection is keyed on name: only the latest row survives.
    let live = store.list_adapter_health().unwrap();
    assert_eq!(live, vec![later.clone()], "on conflict(name) keeps latest");

    // The event log keeps both reports.
    assert_eq!(store.event_count().unwrap(), 2);

    // Replay re-folds both events in order; the name-keyed projection collapses
    // back to the same single latest row.
    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 0);
    assert_eq!(
        store.list_adapter_health().unwrap(),
        live,
        "replay reconstructs the deduped adapter_health row identically",
    );
}

// ---------------------------------------------------------------------------
// Global (None) evidence: recorded unattached, no work order touched, and the
// Uuid::nil <-> None mapping survives replay as exactly one unattached row.
// ---------------------------------------------------------------------------

#[test]
fn global_evidence_stays_unattached_through_replay() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let evidence = Evidence {
        kind: "policy.digest".to_owned(),
        uri: "sha256:global".to_owned(),
        captured_at: anchor,
    };

    store.record_evidence(None, &evidence).unwrap();

    // The evidence is listed, and no work order projection was created or
    // touched (there are none).
    assert_eq!(store.list_evidence().unwrap(), vec![evidence.clone()]);
    assert!(store.list_work_orders().unwrap().is_empty());

    // The event aggregate_id is the nil Uuid (the None mapping), and the
    // evidence projection row has a null work_order_id.
    let aggregate_id: String = store
        .conn
        .query_row("select aggregate_id from events", [], |row| row.get(0))
        .unwrap();
    assert_eq!(aggregate_id, Uuid::nil().to_string());
    let attached: i64 = store
        .conn
        .query_row(
            "select count(*) from evidence where work_order_id is not null",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(attached, 0, "global evidence projects work_order_id null");

    // Replay rebuilds exactly one unattached evidence row (nil <-> None).
    store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(store.list_evidence().unwrap(), vec![evidence]);
    let rows: i64 = store
        .conn
        .query_row("select count(*) from evidence", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 1);
    let attached_after: i64 = store
        .conn
        .query_row(
            "select count(*) from evidence where work_order_id is not null",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(attached_after, 0, "still unattached after replay");
}

// ---------------------------------------------------------------------------
// events_after surfaces a decode error rather than silently dropping or
// panicking on a malformed stored event.
// ---------------------------------------------------------------------------

#[test]
fn events_after_returns_error_on_malformed_event_row() {
    let store = SqliteStore::in_memory().unwrap();

    // A non-UUID aggregate_id cannot be parsed back into a Uuid; events_after
    // must surface this as an Err, never a panic or a silently skipped row.
    store
        .conn
        .execute(
            "insert into events (aggregate_id, event_type, data) values (?1, ?2, ?3)",
            params!["not-a-uuid", "work_order.submitted", "{}"],
        )
        .unwrap();
    assert!(
        store.events_after(0).is_err(),
        "a non-UUID aggregate_id must produce an Err",
    );

    // A second store with valid aggregate_id but non-JSON data column must also
    // surface a decode error rather than dropping the row.
    let other = SqliteStore::in_memory().unwrap();
    other
        .conn
        .execute(
            "insert into events (aggregate_id, event_type, data) values (?1, ?2, ?3)",
            params![
                Uuid::new_v4().to_string(),
                "work_order.submitted",
                "{ not json"
            ],
        )
        .unwrap();
    assert!(
        other.events_after(0).is_err(),
        "a non-JSON data column must produce an Err",
    );
}

// ---------------------------------------------------------------------------
// ask_response / escalation_packet / process_observation toolplane kinds list
// live and reconstruct identically after a replay rebuild.
// ---------------------------------------------------------------------------

#[test]
fn ask_escalation_process_kinds_replay_identically() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let ask = AskResponse {
        id: Uuid::new_v4(),
        request: AskRequest {
            question: "what owns dispatch?".to_owned(),
            kind: Some(AskKind::Code),
            subject: Some("t/s/ask".to_owned()),
            context: json!({}),
        },
        route: AskRoute {
            primary: "jeryu".to_owned(),
            alternates: vec!["local".to_owned()],
            reason: "code question".to_owned(),
        },
        answer: "the dispatcher".to_owned(),
        confidence: "high".to_owned(),
        observations: Vec::new(),
        evidence: vec![Evidence {
            kind: "ask.answer".to_owned(),
            uri: "sha256:ask".to_owned(),
            captured_at: anchor,
        }],
        created_at: anchor,
    };
    let escalation = EscalationPacket {
        id: Uuid::new_v4(),
        title: "needs approval".to_owned(),
        reason: "risk tier crossed".to_owned(),
        risk_tier: RiskTier::R2,
        requested_approval: true,
        rollback_plan: Some("revert route".to_owned()),
        evidence: vec![Evidence {
            kind: "escalation.context".to_owned(),
            uri: "sha256:escalation".to_owned(),
            captured_at: anchor,
        }],
        created_at: anchor,
    };
    let observation = ProcessObservation {
        id: Uuid::new_v4(),
        process_key: "worker-1".to_owned(),
        command: Some("jmcpd serve".to_owned()),
        status: ProcessStatus::Running,
        pty: None,
        stuck: false,
        diagnostic_class: None,
        started_at: Some(anchor),
        updated_at: anchor + Duration::minutes(1),
    };

    store.record_ask_response(&ask).unwrap();
    store.record_escalation_packet(&escalation).unwrap();
    store.record_process_observation(&observation).unwrap();

    assert_eq!(store.list_ask_responses().unwrap(), vec![ask.clone()]);
    assert_eq!(
        store.list_escalation_packets().unwrap(),
        vec![escalation.clone()]
    );
    assert_eq!(
        store.list_process_observations().unwrap(),
        vec![observation.clone()]
    );

    let checkpoint = store.rebuild_work_order_projection_from_events().unwrap();
    assert_eq!(checkpoint.rebuilt_work_orders, 0);
    assert_eq!(store.list_ask_responses().unwrap(), vec![ask]);
    assert_eq!(store.list_escalation_packets().unwrap(), vec![escalation]);
    assert_eq!(
        store.list_process_observations().unwrap(),
        vec![observation]
    );
}

// ---------------------------------------------------------------------------
// A toolplane event with neither an id nor a timestamp key still replays into a
// row (random Uuid id + Utc::now updated_at), never dropped or errored.
// ---------------------------------------------------------------------------

#[test]
fn toolplane_event_without_id_or_timestamp_replays_into_a_row() {
    let store = SqliteStore::in_memory().unwrap();

    // Inject a toolplane-kinded event whose data carries no `id` and no
    // recognized timestamp key. Replay must mint a Uuid and an Utc::now
    // updated_at for it rather than skipping or erroring.
    store
        .conn
        .execute(
            "insert into events (aggregate_id, event_type, data) values (?1, ?2, ?3)",
            params![
                Uuid::new_v4().to_string(),
                "ask.response.recorded",
                json!({ "answer": "no id, no timestamp" }).to_string()
            ],
        )
        .unwrap();

    store.rebuild_work_order_projection_from_events().unwrap();

    let rows: i64 = store
        .conn
        .query_row(
            "select count(*) from toolplane_records where kind = ?1",
            ["ask_response"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rows, 1, "the id/timestamp-less toolplane event replays");

    let (id, updated_at): (String, String) = store
        .conn
        .query_row(
            "select id, updated_at from toolplane_records where kind = ?1",
            ["ask_response"],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(
        id.starts_with("ask_response:"),
        "missing id is stored with the application-level record key",
    );
    assert!(
        !updated_at.is_empty(),
        "missing timestamp is filled with an Utc::now value",
    );
}

// ---------------------------------------------------------------------------
// search_memory_records clamps the requested limit to at most 100 results.
// ---------------------------------------------------------------------------

#[test]
fn search_memory_records_clamps_limit_to_one_hundred() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = chrono::DateTime::parse_from_rfc3339("2025-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    // Record more than 100 records that all match the same query term.
    for index in 0..150 {
        let record = MemoryRecord {
            id: Uuid::new_v4(),
            lesson: format!("dispatcher routing lesson {index}"),
            scope: "repo:jmcp".to_owned(),
            source_evidence: vec![Evidence {
                kind: "note".to_owned(),
                uri: format!("sha256:memory-{index}"),
                captured_at: anchor,
            }],
            freshness: "fresh".to_owned(),
            counterexamples: Vec::new(),
            poisoning_checks: vec!["source-evidence-present".to_owned()],
            promotion_policy: "jmcp".to_owned(),
            state: MemoryPromotionState::Promoted,
            expires_at: Some(anchor + Duration::days(7)),
            created_at: anchor,
            updated_at: anchor + Duration::seconds(index),
        };
        store.record_memory_record(&record).unwrap();
    }

    let query = MemoryQuery {
        query: "dispatcher".to_owned(),
        scope: None,
        states: Vec::new(),
        limit: Some(500),
    };
    let results = store.search_memory_records(&query).unwrap();
    assert_eq!(
        results.len(),
        100,
        "an over-large limit is clamped to the 100-result ceiling",
    );
}

fn tool_observation_at(observed_at: chrono::DateTime<Utc>) -> ToolObservation {
    ToolObservation {
        id: Uuid::new_v4(),
        call_id: Uuid::new_v4(),
        capability_id: "jeryu.codegraph.query".to_owned(),
        mode: ToolCallMode::DryRun,
        status: ToolCallStatus::DryRunReady,
        output: json!({ "dryRun": true }),
        evidence: Vec::new(),
        redacted: false,
        replay_safe: true,
        diagnostic_class: None,
        plan_id: None,
        plan_node_id: None,
        observed_at,
    }
}

#[test]
fn tool_observations_keep_observed_at_order_after_projection_rebuild() {
    let store = SqliteStore::in_memory().unwrap();
    let anchor = migration_test_anchor();

    // Record observations whose observed_at timestamps are intentionally out of
    // insertion order. Before the record_updated_at fix the live write path fell
    // back to Utc::now() (insertion order) while the replay/rebuild path read
    // observedAt, so the two orderings diverged after a projection rebuild.
    let offsets = [10_i64, 30, 5, 20, 15];
    for offset in offsets {
        let observation = tool_observation_at(anchor + Duration::seconds(offset));
        store.record_tool_observation(&observation).unwrap();
    }

    let live: Vec<(Uuid, chrono::DateTime<Utc>)> = store
        .list_tool_observations()
        .unwrap()
        .into_iter()
        .map(|obs| (obs.id, obs.observed_at))
        .collect();

    // The live list must already be ordered by observed_at descending, proving
    // the persisted updated_at column derives from observedAt rather than the
    // write-time clock.
    let mut expected = live.clone();
    expected.sort_by(|a, b| b.1.cmp(&a.1));
    assert_eq!(live, expected, "live order must be observed_at descending");

    store.rebuild_work_order_projection_from_events().unwrap();

    let rebuilt: Vec<(Uuid, chrono::DateTime<Utc>)> = store
        .list_tool_observations()
        .unwrap()
        .into_iter()
        .map(|obs| (obs.id, obs.observed_at))
        .collect();

    assert_eq!(
        rebuilt, live,
        "rebuilt projection order must match the live order (both observed_at desc)",
    );
}
