use super::*;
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
fn voice_turn_serializes_in_camel_case_and_roundtrips_states() {
    let turn = VoiceTurn {
        id: Uuid::new_v4(),
        turn_id: "turn_123".to_owned(),
        session_id: Some("session_123".to_owned()),
        channel: "voice".to_owned(),
        speaker_id: "jmcp-voiced".to_owned(),
        state: VoiceTurnState::AudioStarted,
        transcript: "capture the transcript".to_owned(),
        reply: "assistant reply".to_owned(),
        confidence: 0.91,
        tool_policy_decision: Some("allowed".to_owned()),
        tool_name: Some("local-llm".to_owned()),
        confirmation_required: true,
        confirmation_evidence: vec![Evidence {
            kind: "voice.transcript".to_owned(),
            uri: "sha256:voice".to_owned(),
            captured_at: Utc::now(),
        }],
        audio: VoiceTurnAudio {
            input_hash: Some("sha256:input".to_owned()),
            input_ref: Some("/tmp/turn/input.wav".to_owned()),
            input_sample_rate: Some(16_000),
            output_hash: Some("sha256:output".to_owned()),
            output_ref: Some("/tmp/turn/output.wav".to_owned()),
            output_sample_rate: Some(48_000),
            fallback_voice: false,
            voice_profile_hash: Some("sha256:profile".to_owned()),
        },
        metrics: VoiceTurnMetrics {
            first_token_latency_ms: Some(120.0),
            first_audio_latency_ms: Some(340.0),
            asr_rtf: Some(0.5),
            tts_rtf: Some(0.8),
            underruns: 1,
            clipping_count: 2,
        },
        error_class: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        completed_at: Some(Utc::now()),
    };

    let turn_json = serde_json::to_value(turn.clone()).unwrap();
    assert!(turn_json.get("turnId").is_some());
    assert!(turn_json.get("sessionId").is_some());
    assert!(turn_json.get("speakerId").is_some());
    assert!(turn_json.get("toolPolicyDecision").is_some());
    assert!(turn_json.get("confirmationEvidence").is_some());
    assert!(turn_json.get("completedAt").is_some());

    let roundtrip: VoiceTurn = serde_json::from_value(turn_json).unwrap();
    assert_eq!(roundtrip, turn);

    for state in [
        VoiceTurnState::Started,
        VoiceTurnState::Transcribed,
        VoiceTurnState::ReasoningStarted,
        VoiceTurnState::ToolCandidate,
        VoiceTurnState::ConfirmationRequested,
        VoiceTurnState::AudioStarted,
        VoiceTurnState::Completed,
        VoiceTurnState::Interrupted,
        VoiceTurnState::Failed,
    ] {
        let encoded = serde_json::to_string(&state).unwrap();
        let decoded: VoiceTurnState = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, state);
    }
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
