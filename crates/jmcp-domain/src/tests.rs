use super::*;
use chrono::Duration;
use serde_json::json;

#[test]
fn prevents_bad_completion() {
    let mut wo = WorkOrder::submit("t/s/e", "demo", json!({}));
    assert!(wo.complete().is_err());
    wo.lease("worker", Duration::minutes(1)).unwrap();
    wo.complete().unwrap();
}

#[test]
fn approval_must_match_work_order() {
    let mut first = WorkOrder::submit("t/s/one", "demo", json!({}));
    first
        .require_approval("user", Duration::minutes(5))
        .unwrap();
    let second = WorkOrder::submit("t/s/two", "demo", json!({}));
    let mut approval = Approval {
        work_order_id: second.id,
        approver: "user".to_owned(),
        expires_at: Utc::now() + Duration::minutes(5),
        decision: None,
    };

    assert_eq!(
        first.apply_approval(&mut approval, "user", ApprovalDecision::Approved),
        Err(DomainError::lease_wrong_work_order())
    );
}

#[test]
fn challenge_is_single_use_and_token_free() {
    let mut challenge = ApprovalChallenge::new(
        Uuid::new_v4(),
        "telegram:user:42",
        ApprovalChannel::Telegram,
        Some(42),
        Some(99),
        "sha256:test",
        Utc::now() + Duration::minutes(5),
    );
    let actor = ApprovalActor {
        approver: "telegram:user:42".to_owned(),
        telegram_user_id: Some(42),
        telegram_chat_id: Some(99),
    };

    challenge
        .decide(&actor, ApprovalDecision::Approved, Utc::now())
        .unwrap();

    assert_eq!(challenge.state, ApprovalChallengeState::Approved);
    assert_eq!(challenge.decision, Some(ApprovalDecision::Approved));
    assert_eq!(
        challenge.decide(&actor, ApprovalDecision::Rejected, Utc::now()),
        Err(DomainError::approval_already_used())
    );
}

#[test]
fn challenge_rejects_wrong_telegram_actor() {
    let mut challenge = ApprovalChallenge::new(
        Uuid::new_v4(),
        "telegram:user:42",
        ApprovalChannel::Telegram,
        Some(42),
        Some(99),
        "sha256:test",
        Utc::now() + Duration::minutes(5),
    );
    let actor = ApprovalActor {
        approver: "telegram:user:7".to_owned(),
        telegram_user_id: Some(7),
        telegram_chat_id: Some(99),
    };

    assert_eq!(
        challenge.decide(&actor, ApprovalDecision::Approved, Utc::now()),
        Err(DomainError::wrong_approver())
    );
    assert_eq!(challenge.state, ApprovalChallengeState::Pending);
}

#[test]
fn expired_challenge_is_marked_expired() {
    let mut challenge = ApprovalChallenge::new(
        Uuid::new_v4(),
        "user",
        ApprovalChannel::Local,
        None,
        None,
        "sha256:test",
        Utc::now() - Duration::seconds(1),
    );
    let actor = ApprovalActor {
        approver: "user".to_owned(),
        telegram_user_id: None,
        telegram_chat_id: None,
    };

    assert_eq!(
        challenge.decide(&actor, ApprovalDecision::Approved, Utc::now()),
        Err(DomainError::approval_expired())
    );
    assert_eq!(challenge.state, ApprovalChallengeState::Expired);
}

#[test]
fn control_plane_records_serialize_in_camel_case() {
    let session = VoiceSession {
        id: Uuid::new_v4(),
        work_order_id: None,
        channel: "voice".to_owned(),
        transcript: "approve".to_owned(),
        confidence: 0.9,
        candidate: VoiceCandidate {
            decision: ApprovalDecision::Approved,
            risk: VoiceRiskLevel::High,
            confirmation_token: Some("alpha".to_owned()),
        },
        confirmation_evidence: Vec::new(),
        state: VoiceSessionState::Confirmed,
        created_at: Utc::now(),
        updated_at: Utc::now(),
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
        created_at: Utc::now(),
        decided_at: Utc::now(),
    };

    let session_json = serde_json::to_value(session).unwrap();
    let decision_json = serde_json::to_value(decision).unwrap();

    assert!(session_json.get("workOrderId").is_some());
    assert!(session_json.get("createdAt").is_some());
    assert!(decision_json.get("targetKind").is_some());
    assert!(decision_json.get("decidedAt").is_some());
}

#[test]
fn toolplane_risk_tiers_encode_escalation_rules() {
    assert!(RiskTier::R0.auto_allowed());
    assert!(RiskTier::R1.auto_allowed());
    assert!(!RiskTier::R2.auto_allowed());
    assert!(RiskTier::R2.requires_lease());
    assert!(!RiskTier::R2.requires_approval_gate());
    assert!(RiskTier::R3.requires_approval_gate());
    assert!(RiskTier::R4.requires_explicit_human_approval());

    let r5 = EscalationRequirement::for_risk(RiskTier::R5);
    assert!(r5.lease_required);
    assert!(r5.approval_required);
    assert!(r5.explicit_human_approval);
    assert!(r5.rollback_required);
}

#[test]
fn toolplane_records_serialize_in_camel_case() {
    let card = CapabilityCard {
        id: "jeryu.codegraph.query".to_owned(),
        name: "Jeryu Codegraph Query".to_owned(),
        owner: "jeryu".to_owned(),
        provider: "jeryu".to_owned(),
        description: "Answer code questions through the Jeryu code graph.".to_owned(),
        transport: CapabilityTransport::Rest,
        risk_tier: RiskTier::R0,
        schema: json!({ "input": "question" }),
        cost: "local read".to_owned(),
        latency: "local".to_owned(),
        health: HealthLevel::Nominal,
        auth: CapabilityAuth::LocalConfig,
        side_effects: SideEffectClass::ReadOnly,
        escalation: EscalationRequirement::for_risk(RiskTier::R0),
        examples: Vec::new(),
        source: "unit-test".to_owned(),
        updated_at: Utc::now(),
    };
    let call = ToolCallPlan {
        id: Uuid::new_v4(),
        capability_id: card.id.clone(),
        mode: ToolCallMode::DryRun,
        input: json!({ "question": "where is dispatch?" }),
        risk_tier: RiskTier::R0,
        requires_approval: false,
        lease_required: false,
        replay_safe: true,
        idempotency_key: Some("unit".to_owned()),
        plan_id: Some(Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap()),
        plan_node_id: Some("node-1".to_owned()),
        status: ToolCallStatus::DryRunReady,
        created_at: Utc::now(),
    };

    let card_json = serde_json::to_value(card).unwrap();
    let call_json = serde_json::to_value(call).unwrap();

    assert!(card_json.get("riskTier").is_some());
    assert!(card_json.get("sideEffects").is_some());
    assert_eq!(card_json["riskTier"], "r0");
    assert!(call_json.get("capabilityId").is_some());
    assert!(call_json.get("idempotencyKey").is_some());
    assert_eq!(call_json["planId"], "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
    assert_eq!(call_json["planNodeId"], "node-1");
}

#[test]
fn domain_error_repair_context_is_agent_readable() {
    let err = DomainError::lease_expired();
    let repair = err.repair_context();
    let rendered = repair.to_string();
    let rendered_error = err.to_string();

    assert!(rendered.contains(&repair.purpose));
    assert!(rendered.contains(&repair.reason));
    assert!(rendered.contains(repair.docs_url));
    assert!(rendered.contains(&repair.repair_hint));
    for fix in &repair.common_fixes {
        assert!(rendered.contains(fix), "missing fix {fix}: {rendered}");
    }
    assert!(rendered_error.contains(&repair.purpose));
    assert!(rendered_error.contains(&repair.reason));
    assert!(rendered_error.contains(repair.docs_url));
    assert!(rendered_error.contains(&repair.repair_hint));
}
