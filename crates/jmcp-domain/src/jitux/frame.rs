use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{
    action::PreparedAction,
    view::{
        DeckPatch, DeckRankReason, JituxEvidenceRef, JituxSessionError, PaneRankReason, PaneVm,
        PreparedTab,
    },
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JituxFrameBase {
    pub v: u16,
    pub session_id: String,
    pub seq: u64,
    pub frame_id: String,
    pub emitted_at: DateTime<Utc>,
    pub source: JituxFrameSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JituxFrameSource {
    Frontend,
    Projection,
    Agent,
    Adapter,
    Replay,
    Approval,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type")]
pub enum JituxFrame {
    #[serde(rename = "deck.patch")]
    DeckPatch {
        #[serde(flatten)]
        base: JituxFrameBase,
        deck: DeckPatch,
    },
    #[serde(rename = "pane.prepare")]
    PanePrepare {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane: PaneVm,
        reason: String,
    },
    #[serde(rename = "pane.upsert")]
    PaneUpsert {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane: PaneVm,
    },
    #[serde(rename = "pane.commit")]
    PaneCommit {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane_id: String,
    },
    #[serde(rename = "focus.change")]
    FocusChange {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane_id: String,
        reason: DeckRankReason,
    },
    #[serde(rename = "deck.rank.changed")]
    DeckRankChanged {
        #[serde(flatten)]
        base: JituxFrameBase,
        ordered_pane_ids: Vec<String>,
        reasons: Vec<PaneRankReason>,
    },
    #[serde(rename = "card.ghost")]
    CardGhost {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane: PaneVm,
    },
    #[serde(rename = "card.commit")]
    CardCommit {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane_id: String,
    },
    #[serde(rename = "card.hydrated")]
    CardHydrated {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane_id: String,
        prepared_tabs: Vec<PreparedTab>,
    },
    #[serde(rename = "evidence.attach")]
    EvidenceAttach {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane_id: String,
        evidence: Vec<JituxEvidenceRef>,
        #[serde(skip_serializing_if = "Option::is_none")]
        freshness_ms: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        confidence: Option<f32>,
    },
    #[serde(rename = "action.ready")]
    ActionReady {
        #[serde(flatten)]
        base: JituxFrameBase,
        pane_id: String,
        action: PreparedAction,
    },
    #[serde(rename = "session.done")]
    SessionDone {
        #[serde(flatten)]
        base: JituxFrameBase,
        summary: String,
    },
    #[serde(rename = "session.error")]
    SessionError {
        #[serde(flatten)]
        base: JituxFrameBase,
        error: JituxSessionError,
    },
}
