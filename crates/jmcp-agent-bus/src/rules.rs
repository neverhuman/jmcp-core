//! A small rules engine over the agent bus.
//!
//! The engine consumes [`AgentBusEvent`]s and emits a [`RuleHit`] when a watched
//! pattern crosses its threshold (a process exits non-zero, or error lines burst
//! past a count). A hit is the signal an upstream owner turns into an escalation
//! in the effect ledger; the engine itself is store-free and deterministic.

use std::collections::HashMap;

use jmcp_domain::agent_bus::{AgentBusEvent, AgentEventKind, ProcessLifecycle};

/// What a [`Rule`] watches for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RuleTrigger {
    /// A process exited with a non-zero (or unknown) code.
    NonZeroExit,
    /// At least `threshold` terminal lines contained `needle` (case-insensitive).
    ErrorBurst {
        /// The substring that marks a line as concerning.
        needle: String,
        /// How many matching lines fire the rule.
        threshold: usize,
    },
}

/// A named watch over the agent stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule {
    /// Stable rule identity, recorded on the resulting escalation.
    pub id: String,
    /// Human-readable title for the escalation.
    pub title: String,
    /// The pattern this rule watches.
    pub trigger: RuleTrigger,
}

/// A rule firing for a specific agent run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuleHit {
    /// The [`Rule::id`] that fired.
    pub rule_id: String,
    /// The [`Rule::title`] that fired.
    pub title: String,
    /// The agent whose stream tripped the rule.
    pub agent_id: String,
    /// The specific run that tripped the rule.
    pub run_id: String,
    /// Why the rule fired, suitable for the escalation reason.
    pub reason: String,
    /// The observation count at the moment of firing.
    pub count: usize,
}

/// A stateful evaluator: feed it each event in order via [`RulesEngine::observe`].
pub struct RulesEngine {
    rules: Vec<Rule>,
    // (rule_id, agent_id) -> matching-line count, and whether the rule already fired.
    counters: HashMap<(String, String), usize>,
    fired: HashMap<(String, String), bool>,
}

impl RulesEngine {
    /// Build an engine watching `rules`.
    pub fn new(rules: Vec<Rule>) -> Self {
        Self {
            rules,
            counters: HashMap::new(),
            fired: HashMap::new(),
        }
    }

    /// The default watch set: any non-zero exit, plus an error/panic burst.
    pub fn default_rules() -> Vec<Rule> {
        vec![
            Rule {
                id: "agent.process.nonzero-exit".to_owned(),
                title: "Tapped agent exited non-zero".to_owned(),
                trigger: RuleTrigger::NonZeroExit,
            },
            Rule {
                id: "agent.tty.error-burst".to_owned(),
                title: "Tapped agent emitted repeated errors".to_owned(),
                trigger: RuleTrigger::ErrorBurst {
                    needle: "error".to_owned(),
                    threshold: 3,
                },
            },
            Rule {
                id: "agent.tty.panic".to_owned(),
                title: "Tapped agent panicked".to_owned(),
                trigger: RuleTrigger::ErrorBurst {
                    needle: "panic".to_owned(),
                    threshold: 1,
                },
            },
        ]
    }

    /// Build an engine with [`RulesEngine::default_rules`].
    pub fn with_default_rules() -> Self {
        Self::new(Self::default_rules())
    }

    /// Evaluate `event` against every rule, returning any that fired on it.
    pub fn observe(&mut self, event: &AgentBusEvent) -> Vec<RuleHit> {
        let mut hits = Vec::new();
        for rule in &self.rules {
            let key = (rule.id.clone(), event.agent_id.clone());
            if *self.fired.get(&key).unwrap_or(&false) {
                continue;
            }
            let hit = match &rule.trigger {
                RuleTrigger::NonZeroExit => match &event.kind {
                    AgentEventKind::ProcessState {
                        state: ProcessLifecycle::Exited,
                        exit_code,
                    } if *exit_code != Some(0) => Some(RuleHit {
                        rule_id: rule.id.clone(),
                        title: rule.title.clone(),
                        agent_id: event.agent_id.clone(),
                        run_id: event.run_id.clone(),
                        reason: match exit_code {
                            Some(code) => format!("process exited with code {code}"),
                            None => "process exited without a code (signal/abort)".to_owned(),
                        },
                        count: 1,
                    }),
                    _ => None,
                },
                RuleTrigger::ErrorBurst { needle, threshold } => match &event.kind {
                    AgentEventKind::TtyChunk { text, .. }
                        if text.to_lowercase().contains(&needle.to_lowercase()) =>
                    {
                        let counter = self.counters.entry(key.clone()).or_insert(0);
                        *counter += 1;
                        if *counter >= *threshold {
                            Some(RuleHit {
                                rule_id: rule.id.clone(),
                                title: rule.title.clone(),
                                agent_id: event.agent_id.clone(),
                                run_id: event.run_id.clone(),
                                reason: format!("{counter} terminal line(s) matched \"{needle}\""),
                                count: *counter,
                            })
                        } else {
                            None
                        }
                    }
                    _ => None,
                },
            };
            if let Some(hit) = hit {
                self.fired.insert(key, true);
                hits.push(hit);
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmcp_domain::agent_bus::TtyStream;

    fn line(agent: &str, text: &str) -> AgentBusEvent {
        AgentBusEvent::new(
            agent,
            "run-1",
            AgentEventKind::TtyChunk {
                stream: TtyStream::Stderr,
                text: text.to_owned(),
            },
        )
    }

    fn exit(agent: &str, code: Option<i32>) -> AgentBusEvent {
        AgentBusEvent::new(
            agent,
            "run-1",
            AgentEventKind::ProcessState {
                state: ProcessLifecycle::Exited,
                exit_code: code,
            },
        )
    }

    #[test]
    fn nonzero_exit_fires_once() {
        let mut engine = RulesEngine::with_default_rules();
        assert!(engine.observe(&exit("a", Some(0))).is_empty());
        let hits = engine.observe(&exit("a", Some(2)));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rule_id, "agent.process.nonzero-exit");
        // A second non-zero exit for the same agent does not double-fire.
        assert!(engine.observe(&exit("a", Some(5))).is_empty());
    }

    #[test]
    fn error_burst_fires_at_threshold() {
        let mut engine = RulesEngine::with_default_rules();
        assert!(engine.observe(&line("a", "ERROR one")).is_empty());
        assert!(engine.observe(&line("a", "error two")).is_empty());
        let hits = engine.observe(&line("a", "Error three"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rule_id, "agent.tty.error-burst");
        assert_eq!(hits[0].count, 3);
    }

    #[test]
    fn panic_fires_immediately_and_isolates_agents() {
        let mut engine = RulesEngine::with_default_rules();
        let hits = engine.observe(&line("a", "thread 'main' panicked at ..."));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rule_id, "agent.tty.panic");
        // A different agent keeps its own counters.
        assert!(engine.observe(&line("b", "all good")).is_empty());
    }
}
