use anyhow::{bail, Result};
use serde_json::{json, Value};

use crate::{MemoryCommand, PlanCommand, ToolCommand, ZyalCommand};

use super::http::{get_json, post_json, print_json};

pub(super) async fn run_plan(
    client: &reqwest::Client,
    server: &str,
    command: PlanCommand,
) -> Result<()> {
    match command {
        PlanCommand::List => {
            let value = get_json(client, server, "/plans").await?;
            print_json(&value)?;
        }
        PlanCommand::Create {
            title,
            objective,
            steps,
            risk_tier,
        } => {
            let value = post_json(
                client,
                server,
                "/plans",
                &json!({
                    "title": title,
                    "objective": objective,
                    "steps": steps,
                    "riskTier": risk_tier,
                }),
            )
            .await?;
            print_json(&value)?;
        }
        PlanCommand::Execute { id } => {
            let value =
                post_json(client, server, &format!("/plans/{id}/execute"), &json!({})).await?;
            print_json(&value)?;
        }
        PlanCommand::Cancel { id } => {
            let value =
                post_json(client, server, &format!("/plans/{id}/cancel"), &json!({})).await?;
            print_json(&value)?;
        }
    }

    Ok(())
}

pub(super) async fn run_tools(
    client: &reqwest::Client,
    server: &str,
    command: ToolCommand,
) -> Result<()> {
    match command {
        ToolCommand::List => {
            let value = get_json(client, server, "/capabilities?refresh=true").await?;
            print_json(&value)?;
        }
        ToolCommand::Inspect { id } => {
            let tools = get_json(client, server, "/capabilities").await?;
            let Some(items) = tools.as_array() else {
                bail!("capability list response was not an array");
            };
            let Some(tool) = items.iter().find(|item| item["id"] == id) else {
                bail!("tool not found: {id}");
            };
            print_json(tool)?;
        }
        ToolCommand::DryRun { id, input, reason } => {
            let input: Value = serde_json::from_str(&input)?;
            let value = post_json(
                client,
                server,
                &format!("/tools/{id}/dry-run"),
                &json!({ "input": input, "reason": reason }),
            )
            .await?;
            print_json(&value)?;
        }
        ToolCommand::Call {
            id,
            input,
            reason,
            dry_run,
        } => {
            let input: Value = serde_json::from_str(&input)?;
            let path = if dry_run {
                format!("/tools/{id}/dry-run")
            } else {
                format!("/tools/{id}/call")
            };
            let value = post_json(
                client,
                server,
                &path,
                &json!({ "input": input, "reason": reason }),
            )
            .await?;
            print_json(&value)?;
        }
    }

    Ok(())
}

pub(super) async fn run_memory(
    client: &reqwest::Client,
    server: &str,
    command: MemoryCommand,
) -> Result<()> {
    match command {
        MemoryCommand::Query {
            query,
            scope,
            limit,
        } => {
            let value = post_json(
                client,
                server,
                "/memory/query",
                &json!({ "query": query, "scope": scope, "limit": limit }),
            )
            .await?;
            print_json(&value)?;
        }
        MemoryCommand::Propose { payload } => {
            let payload: Value = serde_json::from_str(&payload)?;
            let value = post_json(client, server, "/memory/proposals", &payload).await?;
            print_json(&value)?;
        }
    }

    Ok(())
}

pub(super) async fn run_zyal(
    client: &reqwest::Client,
    server: &str,
    command: ZyalCommand,
) -> Result<()> {
    match command {
        ZyalCommand::Status => {
            let value = get_json(client, server, "/zyal/status").await?;
            print_json(&value)?;
        }
    }

    Ok(())
}
