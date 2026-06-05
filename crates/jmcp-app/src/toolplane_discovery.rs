use jmcp_broker::{DiscoveredTool, ToolRuntime};
use jmcp_domain::{CapabilityCard, CapabilityTransport, HealthLevel, RiskTier, SideEffectClass};

use crate::AppState;

use super::runtime::default_jnoccio_mcp_runtime;
use super::support::card;

impl AppState {
    pub(super) fn discovered_mcp_capabilities(&self) -> Vec<CapabilityCard> {
        let mut cards = Vec::new();
        cards.extend(discover_mcp_cards(self.runtime.clone(), "jeryu", "jeryu"));
        let jnoccio = std::sync::Arc::new(default_jnoccio_mcp_runtime());
        cards.extend(discover_mcp_cards(jnoccio, "jekko", "jnoccio"));
        cards
    }
}

fn discover_mcp_cards(
    runtime: std::sync::Arc<dyn ToolRuntime>,
    owner: &str,
    provider: &str,
) -> Vec<CapabilityCard> {
    let tools = match discover_runtime_blocking(runtime) {
        Ok(tools) => tools,
        Err(_) => return Vec::new(),
    };
    tools
        .into_iter()
        .filter(|tool| !tool.name.trim().is_empty())
        .map(|tool| discovered_mcp_card(tool, owner, provider))
        .collect()
}

fn discover_runtime_blocking(
    runtime: std::sync::Arc<dyn ToolRuntime>,
) -> jmcp_broker::Result<Vec<DiscoveredTool>> {
    std::thread::scope(|scope| {
        scope
            .spawn(move || {
                let executor = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|err| jmcp_broker::BrokerError::Transport {
                        endpoint: "mcp-discovery".to_owned(),
                        detail: format!("failed to start discovery executor: {err}"),
                    })?;
                executor.block_on(runtime.discover())
            })
            .join()
            .map_err(|_| jmcp_broker::BrokerError::Transport {
                endpoint: "mcp-discovery".to_owned(),
                detail: "discovery executor thread panicked".to_owned(),
            })?
    })
}

fn discovered_mcp_card(tool: DiscoveredTool, owner: &str, provider: &str) -> CapabilityCard {
    let id = discovered_capability_id(&tool.name, provider);
    let mut card = card(
        &id,
        &tool.name,
        owner,
        provider,
        &tool.description,
        CapabilityTransport::Mcp,
        if tool.read_only {
            RiskTier::R0
        } else {
            RiskTier::R4
        },
        if tool.read_only {
            SideEffectClass::ReadOnly
        } else {
            SideEffectClass::ExternalMutation
        },
        HealthLevel::Nominal,
    );
    card.schema = tool.input_schema;
    card.source = format!("{provider} MCP tools/list");
    card
}

fn discovered_capability_id(tool_name: &str, provider: &str) -> String {
    if tool_name.starts_with(&format!("{provider}."))
        || matches!(provider, "jeryu") && tool_name.starts_with("jeryu.")
    {
        tool_name.to_owned()
    } else {
        format!("{provider}.{tool_name}")
    }
}
