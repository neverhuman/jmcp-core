use jmcp_domain::{
    MicrotaskCard, MicrotaskInputDefaults, MicrotaskKind, MicrotaskResourceIntent,
    MicrotaskResourceScope, MicrotaskSafetyDefaults, MicrotaskSubject, MicrotaskWorkOrderKind,
};

use crate::{AppError, AppResult};

use super::input_selection::default_model_roots;

pub(crate) const MICROTASK_COUNT: u32 = MICROTASKS.len() as u32;

pub(super) const SUBMITTED_BY: &str = "jmcp.microtask_planner";
const JANKURAI_PROOF_KIND: &str = "jankurai.proof";
const JANKURAI_DIFF_AUDIT_KIND: &str = "jankurai.diff-audit";
const JEKKO_REASON_KIND: &str = "reason";

#[derive(Clone, Copy)]
pub(super) struct MicrotaskDefinition {
    pub(super) id: &'static str,
    pub(super) title: &'static str,
    pub(super) summary: &'static str,
    pub(super) kind: &'static str,
    pub(super) subject: &'static str,
    pub(super) work_order_kind: &'static str,
    pub(super) resource: StaticResourceIntent,
    pub(super) max_stages: u32,
    pub(super) timeout_secs: u64,
    pub(super) accepts_repo: bool,
    pub(super) default_concept: Option<&'static str>,
    pub(super) accepts_model_root: bool,
}

#[derive(Clone, Copy)]
pub(super) struct StaticResourceIntent {
    network: MicrotaskResourceScope,
    gpu: MicrotaskResourceScope,
    speech: MicrotaskResourceScope,
    durable_mutation: MicrotaskResourceScope,
    evidence_goal: &'static str,
}

const LOCAL_ONLY: MicrotaskResourceScope = MicrotaskResourceScope::LocalOnly;
const INVENTORY_ONLY: MicrotaskResourceScope = MicrotaskResourceScope::InventoryOnly;
const EVIDENCE_ONLY: MicrotaskResourceScope = MicrotaskResourceScope::EvidenceOnly;
const NO_RESOURCE: MicrotaskResourceScope = MicrotaskResourceScope::None;

pub(super) const MICROTASKS: &[MicrotaskDefinition] = &[
    MicrotaskDefinition {
        id: "jankurai.repo-refresh-audit",
        title: "Jankurai Repo Refresh Audit",
        summary: "Run a bounded local Jankurai proof pass over the current repository.",
        kind: "jankurai.repo_refresh_audit",
        subject: "jmcp/jankurai/repo-refresh-audit",
        work_order_kind: JANKURAI_PROOF_KIND,
        resource: StaticResourceIntent {
            network: NO_RESOURCE,
            gpu: NO_RESOURCE,
            speech: NO_RESOURCE,
            durable_mutation: NO_RESOURCE,
            evidence_goal: "local repository proof digest",
        },
        max_stages: 2,
        timeout_secs: 600,
        accepts_repo: true,
        default_concept: None,
        accepts_model_root: false,
    },
    MicrotaskDefinition {
        id: "jankurai.changed-path-audit",
        title: "Jankurai Changed Path Audit",
        summary: "Audit changed paths with the local Jankurai diff-audit adapter.",
        kind: "jankurai.changed_path_audit",
        subject: "jmcp/jankurai/changed-path-audit",
        work_order_kind: JANKURAI_DIFF_AUDIT_KIND,
        resource: StaticResourceIntent {
            network: NO_RESOURCE,
            gpu: NO_RESOURCE,
            speech: NO_RESOURCE,
            durable_mutation: NO_RESOURCE,
            evidence_goal: "changed-path digest and review hints",
        },
        max_stages: 2,
        timeout_secs: 600,
        accepts_repo: true,
        default_concept: None,
        accepts_model_root: false,
    },
    MicrotaskDefinition {
        id: "research.concept-scan",
        title: "Research Concept Scan",
        summary: "Queue a guarded concept scan that records evidence goals before any online work.",
        kind: "research.concept_scan",
        subject: "jmcp/jekko/research-concept-scan",
        work_order_kind: JEKKO_REASON_KIND,
        resource: StaticResourceIntent {
            network: EVIDENCE_ONLY,
            gpu: NO_RESOURCE,
            speech: NO_RESOURCE,
            durable_mutation: NO_RESOURCE,
            evidence_goal: "bounded concept evidence map",
        },
        max_stages: 2,
        timeout_secs: 900,
        accepts_repo: false,
        default_concept: Some("JMCP/JCP/JPCM microtask queue design"),
        accepts_model_root: false,
    },
    MicrotaskDefinition {
        id: "router.tool-build-probe",
        title: "Router Tool Build Probe",
        summary:
            "Probe jnoccio-router tool-building readiness without installing or mutating tools.",
        kind: "router.tool_build_probe",
        subject: "jmcp/jekko/router-tool-build-probe",
        work_order_kind: JEKKO_REASON_KIND,
        resource: StaticResourceIntent {
            network: LOCAL_ONLY,
            gpu: NO_RESOURCE,
            speech: NO_RESOURCE,
            durable_mutation: NO_RESOURCE,
            evidence_goal: "local router capability inventory",
        },
        max_stages: 2,
        timeout_secs: 900,
        accepts_repo: true,
        default_concept: None,
        accepts_model_root: false,
    },
    MicrotaskDefinition {
        id: "router.open-model-reasoning-survey",
        title: "Open Model Reasoning Survey",
        summary: "Survey open model reasoning options as bounded evidence, not a download plan.",
        kind: "router.open_model_reasoning_survey",
        subject: "jmcp/jekko/open-model-reasoning-survey",
        work_order_kind: JEKKO_REASON_KIND,
        resource: StaticResourceIntent {
            network: EVIDENCE_ONLY,
            gpu: INVENTORY_ONLY,
            speech: NO_RESOURCE,
            durable_mutation: NO_RESOURCE,
            evidence_goal: "candidate model fit and risk notes",
        },
        max_stages: 2,
        timeout_secs: 900,
        accepts_repo: false,
        default_concept: Some("20B-30B local reasoning models for JMCP evidence tasks"),
        accepts_model_root: true,
    },
    MicrotaskDefinition {
        id: "local-model.inventory-20b-30b",
        title: "Local Model Inventory 20B-30B",
        summary: "Inventory local 20B-30B model readiness without loading weights or using GPU.",
        kind: "local_model.inventory_20b_30b",
        subject: "jmcp/jekko/local-model-inventory",
        work_order_kind: JEKKO_REASON_KIND,
        resource: StaticResourceIntent {
            network: NO_RESOURCE,
            gpu: INVENTORY_ONLY,
            speech: NO_RESOURCE,
            durable_mutation: NO_RESOURCE,
            evidence_goal: "local model root and GPU capacity inventory",
        },
        max_stages: 1,
        timeout_secs: 600,
        accepts_repo: false,
        default_concept: None,
        accepts_model_root: true,
    },
    MicrotaskDefinition {
        id: "local-speech.inventory-asr-tts",
        title: "Local Speech Inventory ASR/TTS",
        summary: "Inventory local ASR and TTS support without installing models or emitting audio.",
        kind: "local_speech.inventory_asr_tts",
        subject: "jmcp/jekko/local-speech-inventory",
        work_order_kind: JEKKO_REASON_KIND,
        resource: StaticResourceIntent {
            network: NO_RESOURCE,
            gpu: INVENTORY_ONLY,
            speech: INVENTORY_ONLY,
            durable_mutation: NO_RESOURCE,
            evidence_goal: "local ASR/TTS capability inventory",
        },
        max_stages: 1,
        timeout_secs: 600,
        accepts_repo: false,
        default_concept: None,
        accepts_model_root: false,
    },
];

pub(super) fn microtask_by_id(id: &str) -> AppResult<&'static MicrotaskDefinition> {
    MICROTASKS
        .iter()
        .find(|microtask| microtask.id == id)
        .ok_or_else(|| AppError::State(format!("unknown microtask: {id}")))
}

pub(super) fn microtask_card(definition: &MicrotaskDefinition) -> MicrotaskCard {
    MicrotaskCard {
        id: definition.id.to_owned(),
        title: definition.title.to_owned(),
        summary: definition.summary.to_owned(),
        kind: MicrotaskKind(definition.kind.to_owned()),
        subject: MicrotaskSubject(definition.subject.to_owned()),
        work_order_kind: MicrotaskWorkOrderKind(definition.work_order_kind.to_owned()),
        resource_intent: resource_intent(definition),
        safety: safety_defaults(definition),
        inputs: input_defaults(definition),
    }
}

fn input_defaults(definition: &MicrotaskDefinition) -> MicrotaskInputDefaults {
    MicrotaskInputDefaults {
        repo: definition.accepts_repo.then(|| ".".to_owned()),
        concept: definition.default_concept.map(str::to_owned),
        model_roots: default_model_roots(definition),
    }
}

pub(super) fn safety_defaults(definition: &MicrotaskDefinition) -> MicrotaskSafetyDefaults {
    MicrotaskSafetyDefaults {
        evidence_oriented: true,
        live: false,
        allow_network: false,
        allow_gpu: false,
        allow_external_durable_mutation: false,
        max_stages: definition.max_stages,
        timeout_secs: definition.timeout_secs,
        submitted_by: SUBMITTED_BY.to_owned(),
    }
}

pub(super) fn resource_intent(definition: &MicrotaskDefinition) -> MicrotaskResourceIntent {
    MicrotaskResourceIntent {
        network: definition.resource.network,
        gpu: definition.resource.gpu,
        speech: definition.resource.speech,
        durable_mutation: definition.resource.durable_mutation,
        evidence_goal: definition.resource.evidence_goal.to_owned(),
    }
}
