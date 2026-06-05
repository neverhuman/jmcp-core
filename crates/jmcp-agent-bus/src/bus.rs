//! The in-process event bus and the transport trait it implements.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use jmcp_domain::agent_bus::AgentBusEvent;
use tokio::sync::broadcast;

/// How many recent events the bus retains per agent for late subscribers.
const BACKLOG_LIMIT: usize = 256;
/// Broadcast channel depth; slow subscribers lag rather than block publishers.
const CHANNEL_DEPTH: usize = 256;

/// A point-in-time summary of one agent's stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentSummary {
    /// The agent's stable identity.
    pub agent_id: String,
    /// Sequence number of the most recently published event (0 if none).
    pub last_seq: u64,
    /// Number of events currently retained in the backlog.
    pub backlog_len: usize,
}

/// The transport seam for the agent bus.
///
/// `publish` assigns the per-agent monotonic `seq` and fans the event out to
/// live subscribers; `subscribe` returns a live receiver; `backlog` replays the
/// retained tail for a freshly attached subscriber. A Kafka-compatible streaming
/// backend (declared in `agent/boundaries.toml`) implements this same trait
/// without touching callers.
pub trait EventBus: Send + Sync {
    /// Publish an event, returning it stamped with its assigned sequence number.
    fn publish(&self, event: AgentBusEvent) -> AgentBusEvent;
    /// Subscribe to live events for `agent_id`.
    fn subscribe(&self, agent_id: &str) -> broadcast::Receiver<AgentBusEvent>;
    /// Recent retained events for `agent_id`, oldest first.
    fn backlog(&self, agent_id: &str) -> Vec<AgentBusEvent>;
    /// Summaries of every agent the bus has seen.
    fn agents(&self) -> Vec<AgentSummary>;
}

struct AgentChannel {
    sender: broadcast::Sender<AgentBusEvent>,
    backlog: VecDeque<AgentBusEvent>,
    next_seq: u64,
}

impl AgentChannel {
    fn new() -> Self {
        let (sender, _) = broadcast::channel(CHANNEL_DEPTH);
        Self {
            sender,
            backlog: VecDeque::with_capacity(BACKLOG_LIMIT),
            next_seq: 1,
        }
    }
}

/// An in-process [`EventBus`] backed by per-agent broadcast channels.
#[derive(Default)]
pub struct InMemoryBus {
    channels: Mutex<HashMap<String, AgentChannel>>,
}

impl InMemoryBus {
    /// Create an empty bus.
    pub fn new() -> Self {
        Self::default()
    }
}

impl EventBus for InMemoryBus {
    fn publish(&self, mut event: AgentBusEvent) -> AgentBusEvent {
        let mut channels = self.channels.lock().expect("agent bus mutex poisoned");
        let channel = channels
            .entry(event.agent_id.clone())
            .or_insert_with(AgentChannel::new);
        event.seq = channel.next_seq;
        channel.next_seq += 1;
        if channel.backlog.len() == BACKLOG_LIMIT {
            channel.backlog.pop_front();
        }
        channel.backlog.push_back(event.clone());
        // A send error only means there are no live subscribers; the backlog
        // still retains the event for whoever attaches next.
        let _ = channel.sender.send(event.clone());
        event
    }

    fn subscribe(&self, agent_id: &str) -> broadcast::Receiver<AgentBusEvent> {
        let mut channels = self.channels.lock().expect("agent bus mutex poisoned");
        channels
            .entry(agent_id.to_owned())
            .or_insert_with(AgentChannel::new)
            .sender
            .subscribe()
    }

    fn backlog(&self, agent_id: &str) -> Vec<AgentBusEvent> {
        let channels = self.channels.lock().expect("agent bus mutex poisoned");
        channels
            .get(agent_id)
            .map(|channel| channel.backlog.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn agents(&self) -> Vec<AgentSummary> {
        let channels = self.channels.lock().expect("agent bus mutex poisoned");
        let mut summaries = channels
            .iter()
            .map(|(agent_id, channel)| AgentSummary {
                agent_id: agent_id.clone(),
                last_seq: channel.next_seq.saturating_sub(1),
                backlog_len: channel.backlog.len(),
            })
            .collect::<Vec<_>>();
        summaries.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));
        summaries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmcp_domain::agent_bus::{AgentEventKind, TtyStream};

    fn chunk(text: &str) -> AgentEventKind {
        AgentEventKind::TtyChunk {
            stream: TtyStream::Stdout,
            text: text.to_owned(),
        }
    }

    #[test]
    fn publish_assigns_monotonic_seq_per_agent() {
        let bus = InMemoryBus::new();
        let first = bus.publish(AgentBusEvent::new("a", "r", chunk("one")));
        let second = bus.publish(AgentBusEvent::new("a", "r", chunk("two")));
        let other = bus.publish(AgentBusEvent::new("b", "r", chunk("one")));
        assert_eq!(first.seq, 1);
        assert_eq!(second.seq, 2);
        assert_eq!(other.seq, 1);
    }

    #[test]
    fn backlog_replays_in_order() {
        let bus = InMemoryBus::new();
        bus.publish(AgentBusEvent::new("a", "r", chunk("one")));
        bus.publish(AgentBusEvent::new("a", "r", chunk("two")));
        let backlog = bus.backlog("a");
        assert_eq!(backlog.len(), 2);
        assert_eq!(backlog[0].seq, 1);
        assert_eq!(backlog[1].seq, 2);
        assert!(bus.backlog("missing").is_empty());
    }

    #[tokio::test]
    async fn subscriber_receives_published_events() {
        let bus = InMemoryBus::new();
        let mut rx = bus.subscribe("a");
        let sent = bus.publish(AgentBusEvent::new("a", "r", chunk("live")));
        let got = rx.recv().await.unwrap();
        assert_eq!(got, sent);
    }

    #[test]
    fn agents_lists_summaries_sorted() {
        let bus = InMemoryBus::new();
        bus.publish(AgentBusEvent::new("b", "r", chunk("x")));
        bus.publish(AgentBusEvent::new("a", "r", chunk("x")));
        bus.publish(AgentBusEvent::new("a", "r", chunk("y")));
        let agents = bus.agents();
        assert_eq!(agents.len(), 2);
        assert_eq!(agents[0].agent_id, "a");
        assert_eq!(agents[0].last_seq, 2);
        assert_eq!(agents[0].backlog_len, 2);
        assert_eq!(agents[1].agent_id, "b");
    }

    #[test]
    fn backlog_is_bounded() {
        let bus = InMemoryBus::new();
        for i in 0..(BACKLOG_LIMIT + 10) {
            bus.publish(AgentBusEvent::new("a", "r", chunk(&i.to_string())));
        }
        let backlog = bus.backlog("a");
        assert_eq!(backlog.len(), BACKLOG_LIMIT);
        // Oldest entries were evicted; the tail is the most recent.
        assert_eq!(backlog.last().unwrap().seq, (BACKLOG_LIMIT + 10) as u64);
    }
}
