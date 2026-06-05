//! Deterministic streaming/barge-in harness + latency ledger for the voice loop.
//!
//! The real low-latency loop streams partial ASR, fast-paths an early intent
//! while deeper reasoning continues, streams TTS, and cancels on barge-in. Real
//! partial-ASR is a live-gated follow-on; this module is the bounded, fully
//! deterministic core that models the control flow and measures stage latency,
//! so the timing contract (fast-path before reasoning completes, barge-in
//! cancels an in-flight turn, percentiles computed) is testable offline.

/// An input arriving on the voice loop.
#[derive(Clone, Debug, PartialEq)]
pub enum VoiceInput {
    /// A streaming partial transcript with recognizer confidence in `[0,1]`.
    Partial {
        /// Partial transcript text.
        text: String,
        /// Recognizer confidence.
        confidence: f64,
    },
    /// The finalized transcript for the utterance.
    Final {
        /// Final transcript text.
        text: String,
    },
    /// New speech arrived mid-response — cancel and replan.
    BargeIn,
}

/// An event the loop emits as it processes input.
#[derive(Clone, Debug, PartialEq)]
pub enum LoopEvent {
    /// A confident partial crossed the gate; an early intent is available before
    /// the final transcript, so routing can start immediately.
    IntentReady {
        /// The text the fast-path intent was derived from.
        text: String,
    },
    /// Deep reasoning started for the finalized transcript.
    Reasoning,
    /// A streamed answer fragment.
    AnswerChunk {
        /// The answer fragment text.
        text: String,
    },
    /// The turn finished normally.
    TurnComplete,
    /// The in-flight turn was cancelled by barge-in.
    Cancelled,
}

/// A bounded, deterministic voice-loop state machine.
pub struct VoiceBrainLoop {
    confidence_gate: f64,
    intent_emitted: bool,
    active: bool,
}

impl VoiceBrainLoop {
    /// Create a loop that fast-paths partials at or above `confidence_gate`.
    pub fn new(confidence_gate: f64) -> Self {
        Self {
            confidence_gate,
            intent_emitted: false,
            active: false,
        }
    }

    /// Process one input, returning the events it produces in order.
    pub fn observe(&mut self, input: VoiceInput) -> Vec<LoopEvent> {
        match input {
            VoiceInput::Partial { text, confidence } => {
                // Confidence-gated: a weak partial is ignored (no premature route),
                // and the fast-path intent fires at most once per utterance.
                if confidence < self.confidence_gate || self.intent_emitted {
                    return Vec::new();
                }
                self.intent_emitted = true;
                self.active = true;
                vec![LoopEvent::IntentReady { text }]
            }
            VoiceInput::Final { text } => {
                self.active = true;
                let mut events = vec![LoopEvent::Reasoning];
                for chunk in chunk_answer(&text) {
                    events.push(LoopEvent::AnswerChunk { text: chunk });
                }
                events.push(LoopEvent::TurnComplete);
                self.reset();
                events
            }
            VoiceInput::BargeIn => {
                if !self.active {
                    return Vec::new();
                }
                self.reset();
                vec![LoopEvent::Cancelled]
            }
        }
    }

    fn reset(&mut self) {
        self.intent_emitted = false;
        self.active = false;
    }
}

/// Split an answer into deterministic streamed chunks (one per sentence-ish unit).
fn chunk_answer(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split_inclusive(['.', '!', '?'])
        .map(|piece| piece.trim().to_owned())
        .filter(|piece| !piece.is_empty())
        .collect()
}

/// Records per-stage latency samples and reports percentiles.
#[derive(Default)]
pub struct LatencyLedger {
    samples_ms: Vec<f64>,
}

impl LatencyLedger {
    /// Create an empty ledger.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one stage latency sample in milliseconds.
    pub fn record(&mut self, ms: f64) {
        self.samples_ms.push(ms);
    }

    /// Number of recorded samples.
    pub fn len(&self) -> usize {
        self.samples_ms.len()
    }

    /// Whether any samples have been recorded.
    pub fn is_empty(&self) -> bool {
        self.samples_ms.is_empty()
    }

    /// The nearest-rank percentile (`p` in `[0,100]`), or `None` when empty.
    pub fn percentile(&self, p: f64) -> Option<f64> {
        if self.samples_ms.is_empty() {
            return None;
        }
        let mut sorted = self.samples_ms.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let clamped = p.clamp(0.0, 100.0);
        let rank = (clamped / 100.0 * sorted.len() as f64).ceil() as usize;
        let index = rank.saturating_sub(1).min(sorted.len() - 1);
        Some(sorted[index])
    }

    /// `(p50, p95, p99)` percentiles, each `None` when no samples exist.
    pub fn summary(&self) -> (Option<f64>, Option<f64>, Option<f64>) {
        (
            self.percentile(50.0),
            self.percentile(95.0),
            self.percentile(99.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confident_partial_fast_paths_intent_once() {
        let mut loop_ = VoiceBrainLoop::new(0.6);
        // Weak partial is ignored (no premature routing).
        assert!(loop_
            .observe(VoiceInput::Partial {
                text: "ask jer".to_owned(),
                confidence: 0.3,
            })
            .is_empty());
        // Confident partial fast-paths an intent.
        assert_eq!(
            loop_.observe(VoiceInput::Partial {
                text: "ask jeryu about".to_owned(),
                confidence: 0.8,
            }),
            vec![LoopEvent::IntentReady {
                text: "ask jeryu about".to_owned()
            }]
        );
        // A second confident partial does not re-emit the intent.
        assert!(loop_
            .observe(VoiceInput::Partial {
                text: "ask jeryu about dispatch".to_owned(),
                confidence: 0.9,
            })
            .is_empty());
    }

    #[test]
    fn final_streams_reasoning_then_chunks_then_complete() {
        let mut loop_ = VoiceBrainLoop::new(0.6);
        let events = loop_.observe(VoiceInput::Final {
            text: "Found it. It routes to jeryu.".to_owned(),
        });
        assert_eq!(events.first(), Some(&LoopEvent::Reasoning));
        assert_eq!(events.last(), Some(&LoopEvent::TurnComplete));
        let chunks: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                LoopEvent::AnswerChunk { text } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            chunks,
            vec!["Found it.".to_owned(), "It routes to jeryu.".to_owned()]
        );
    }

    #[test]
    fn barge_in_cancels_in_flight_turn_only() {
        let mut loop_ = VoiceBrainLoop::new(0.6);
        // No active turn -> barge-in is a no-op.
        assert!(loop_.observe(VoiceInput::BargeIn).is_empty());
        // Start a turn, then barge in -> cancelled.
        loop_.observe(VoiceInput::Partial {
            text: "hello".to_owned(),
            confidence: 0.9,
        });
        assert_eq!(
            loop_.observe(VoiceInput::BargeIn),
            vec![LoopEvent::Cancelled]
        );
        // After cancel, the loop is idle again.
        assert!(loop_.observe(VoiceInput::BargeIn).is_empty());
    }

    #[test]
    fn latency_ledger_reports_percentiles() {
        let mut ledger = LatencyLedger::new();
        assert_eq!(ledger.summary(), (None, None, None));
        for ms in [100.0, 150.0, 200.0, 250.0, 300.0] {
            ledger.record(ms);
        }
        let (p50, p95, p99) = ledger.summary();
        assert_eq!(p50, Some(200.0));
        assert_eq!(p95, Some(300.0));
        assert_eq!(p99, Some(300.0));
        assert_eq!(ledger.len(), 5);
    }
}
