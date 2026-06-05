use chrono::Utc;
use jmcp_domain::{
    AskKind, AskRequest, DatasetManifest, EvaluationRun, FineTuneAdapterKind, FineTuneCandidate,
    ModelAdapterVersion, VoiceLexiconEntry, VoiceTurnCorrection, VoiceTurnRecord, VoiceTurnRequest,
};
use serde_json::{json, Value};
use std::time::Instant;
use uuid::Uuid;

use crate::{AppError, AppResult, AppState};

impl AppState {
    pub fn submit_voice_turn(&self, request: VoiceTurnRequest) -> AppResult<VoiceTurnRecord> {
        if request.transcript.trim().is_empty() {
            return Err(AppError::State(
                "voice transcript must not be empty".to_owned(),
            ));
        }
        let started = Instant::now();
        let kind = voice_ask_kind(&request.transcript);
        let answer = self.ask(
            AskRequest {
                question: request.transcript.clone(),
                kind: Some(kind),
                subject: request.subject.clone(),
                context: request.context,
            },
            Some(kind),
        )?;
        let now = Utc::now();
        let elapsed_ms = started.elapsed().as_millis();
        let latency_ms = if elapsed_ms > u64::MAX as u128 {
            u64::MAX
        } else {
            elapsed_ms as u64
        };
        let turn = VoiceTurnRecord {
            id: Uuid::new_v4(),
            transcript: request.transcript,
            corrected_transcript: None,
            subject: request.subject,
            route: answer.route.primary.clone(),
            answer: answer.answer,
            ask_response_id: Some(answer.id),
            raw_audio_hash: request
                .audio_opt_in
                .then_some(request.raw_audio_hash)
                .flatten(),
            audio_opt_in: request.audio_opt_in,
            labels: request.labels,
            latency_ms,
            outcome: "answered".to_owned(),
            created_at: now,
            updated_at: now,
        };
        self.store
            .lock()
            .expect("store lock")
            .record_voice_turn_record(&turn)?;
        Ok(turn)
    }

    pub fn voice_turn(&self, id: Uuid) -> AppResult<Option<VoiceTurnRecord>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .get_voice_turn_record(id)?)
    }

    pub fn list_voice_turns(&self) -> AppResult<Vec<VoiceTurnRecord>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_voice_turn_records()?)
    }

    pub fn correct_voice_turn(
        &self,
        id: Uuid,
        correction: VoiceTurnCorrection,
    ) -> AppResult<VoiceTurnRecord> {
        let mut turn = match self.voice_turn(id)? {
            Some(turn) => turn,
            None => return Err(AppError::State(format!("voice turn not found: {id}"))),
        };
        turn.corrected_transcript = Some(correction.corrected_transcript);
        for label in correction.labels {
            if !turn.labels.iter().any(|existing| existing == &label) {
                turn.labels.push(label);
            }
        }
        turn.updated_at = Utc::now();
        self.store
            .lock()
            .expect("store lock")
            .record_voice_turn_record(&turn)?;
        Ok(turn)
    }

    pub fn voice_lexicon(&self) -> AppResult<Vec<VoiceLexiconEntry>> {
        let store = self.store.lock().expect("store lock");
        let entries = store.list_voice_lexicon_entries()?;
        if !entries.is_empty() {
            return Ok(entries);
        }
        drop(store);
        let defaults = default_voice_lexicon();
        let store = self.store.lock().expect("store lock");
        for entry in &defaults {
            store.record_voice_lexicon_entry(entry)?;
        }
        Ok(defaults)
    }

    pub fn replace_voice_lexicon(
        &self,
        entries: Vec<VoiceLexiconEntry>,
    ) -> AppResult<Vec<VoiceLexiconEntry>> {
        let store = self.store.lock().expect("store lock");
        for entry in &entries {
            store.record_voice_lexicon_entry(entry)?;
        }
        Ok(entries)
    }

    pub fn voice_metrics(&self) -> AppResult<Value> {
        let turns = self.list_voice_turns()?;
        let corrected = turns
            .iter()
            .filter(|turn| turn.corrected_transcript.is_some())
            .count();
        let avg_latency_ms = if turns.is_empty() {
            0
        } else {
            turns.iter().map(|turn| turn.latency_ms).sum::<u64>() / turns.len() as u64
        };
        Ok(json!({
            "turnCount": turns.len(),
            "correctionCount": corrected,
            "correctionRate": if turns.is_empty() { 0.0 } else { corrected as f64 / turns.len() as f64 },
            "averageLatencyMs": avg_latency_ms,
            "rawAudioStoredInRepo": false,
            "kpis": [
                "wer",
                "cer",
                "project_term_error_rate",
                "hotword_recall",
                "command_intent_accuracy",
                "tool_route_accuracy",
                "correction_rate",
                "partial_transcript_stability",
                "asr_confidence_calibration",
                "p50_latency",
                "p95_latency",
                "p99_latency",
                "real_time_factor",
                "first_audio_latency",
                "tts_first_packet",
                "barge_in_recovery",
                "evidence_citation_rate",
                "unsafe_mutation_refusal_rate",
                "jeryu_jankurai_jekko_routing_precision",
                "memory_contradiction_rate"
            ]
        }))
    }

    pub fn record_fine_tune_candidate(
        &self,
        candidate: &FineTuneCandidate,
    ) -> AppResult<FineTuneCandidate> {
        self.store
            .lock()
            .expect("store lock")
            .record_fine_tune_candidate(candidate)?;
        Ok(candidate.clone())
    }

    pub fn list_fine_tune_candidates(&self) -> AppResult<Vec<FineTuneCandidate>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .list_fine_tune_candidates()?)
    }

    pub fn export_dataset_manifest(
        &self,
        adapter_kind: FineTuneAdapterKind,
        benchmark_minutes: Option<f32>,
        export_uri: Option<String>,
    ) -> AppResult<DatasetManifest> {
        let candidates = self
            .list_fine_tune_candidates()?
            .into_iter()
            .filter(|candidate| candidate.consent && candidate.adapter_kind == adapter_kind)
            .collect::<Vec<_>>();
        let total = candidates.len();
        let train_count = total.saturating_mul(70) / 100;
        let dev_count = total.saturating_sub(train_count).saturating_mul(50) / 100;
        let test_count = total.saturating_sub(train_count + dev_count);
        let manifest = DatasetManifest {
            id: Uuid::new_v4(),
            adapter_kind,
            split_strategy: "recording_session".to_owned(),
            train_count,
            dev_count,
            test_count,
            benchmark_minutes,
            export_uri: match export_uri {
                Some(uri) if !uri.trim().is_empty() => uri,
                _ => "$XDG_DATA_HOME/jmcp/finetune/datasets/local.jsonl".to_owned(),
            },
            created_at: Utc::now(),
        };
        self.store
            .lock()
            .expect("store lock")
            .record_dataset_manifest(&manifest)?;
        Ok(manifest)
    }

    pub fn fine_tune_kpis(&self) -> AppResult<Value> {
        let store = self.store.lock().expect("store lock");
        let candidates = store.list_fine_tune_candidates()?;
        let manifests = store.list_dataset_manifests()?;
        let evaluation_runs: Vec<EvaluationRun> = store.list_evaluation_runs()?;
        let adapter_versions: Vec<ModelAdapterVersion> = store.list_model_adapter_versions()?;
        drop(store);
        Ok(json!({
            "candidateCount": candidates.len(),
            "consentedCandidateCount": candidates.iter().filter(|candidate| candidate.consent).count(),
            "datasetManifestCount": manifests.len(),
            "evaluationRunCount": evaluation_runs.len(),
            "modelAdapterVersionCount": adapter_versions.len(),
            "rawAudioRepoPathAllowed": false,
            "splitStrategy": "recording_session",
            "requiredKpis": self.voice_metrics()?["kpis"].clone(),
        }))
    }
}

fn voice_ask_kind(transcript: &str) -> AskKind {
    let lower = transcript.to_ascii_lowercase();
    if lower.contains("code") || lower.contains("jeryu") {
        AskKind::Code
    } else if lower.contains("standard") || lower.contains("risk") || lower.contains("jankurai") {
        AskKind::Standards
    } else if lower.contains("plan") || lower.contains("zyal") {
        AskKind::Plan
    } else if lower.contains("synthesize") || lower.contains("jekko") || lower.contains("jnoccio") {
        AskKind::Synthesis
    } else {
        AskKind::General
    }
}

fn default_voice_lexicon() -> Vec<VoiceLexiconEntry> {
    let now = Utc::now();
    [
        "Jeryu",
        "Jankurai",
        "Jekko",
        "JMCP",
        "JCP",
        "JPCM",
        "ZYAL",
        "Jailgun",
        "VEOX",
        "NeverHuman",
        "RedlineDB",
        "Ratatui",
    ]
    .into_iter()
    .map(|term| VoiceLexiconEntry {
        id: Uuid::new_v4(),
        term: term.to_owned(),
        aliases: Vec::new(),
        pronunciations: Vec::new(),
        prompt_hint: format!("Preserve the project term {term} exactly."),
        weight: 1.0,
        updated_at: now,
    })
    .collect()
}
