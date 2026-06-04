use anyhow::{Context, Result};
use jcp_core::{Envelope, LocalSigner, Subject};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command as ProcessCommand,
};

mod http;
mod voice;

use crate::doctor::doctor_env;
use crate::{
    Args, Command, DoctorCommand, JailgunCommand, MemoryCommand, PlanCommand, ToolCommand,
    ZyalCommand,
};

use http::{get_json, post_json, print_json};
use voice::run_telegram;

pub(super) async fn run(args: Args) -> Result<()> {
    let Args { server, command } = args;
    let client = reqwest::Client::new();

    match command {
        Command::Health => {
            let value = get_json(&client, &server, "/health").await?;
            print_json(&value)?;
        }
        Command::Doctor { command } => match command {
            DoctorCommand::Env => doctor_env(&server)?,
        },
        Command::Telegram { command } => run_telegram(command).await?,
        Command::Submit {
            subject,
            kind,
            payload,
        } => {
            let payload: Value = serde_json::from_str(&payload)?;
            let signer = LocalSigner::load_or_create_default()?;
            let envelope = signer.sign(Envelope::new(subject.parse::<Subject>()?, kind, payload));
            let value = post_json(&client, &server, "/work-orders", &envelope).await?;
            print_json(&value)?;
        }
        Command::Approve { token, approver } => {
            let value = post_json(
                &client,
                &server,
                "/approvals/approve",
                &json!({ "token": token, "approver": approver }),
            )
            .await?;
            print_json(&value)?;
        }
        Command::Deny { token, approver } => {
            let value = post_json(
                &client,
                &server,
                "/approvals/deny",
                &json!({ "token": token, "approver": approver }),
            )
            .await?;
            print_json(&value)?;
        }
        Command::WorkOrders | Command::List => {
            let value = get_json(&client, &server, "/work-orders").await?;
            print_json(&value)?;
        }
        Command::Evidence => {
            let value = get_json(&client, &server, "/evidence").await?;
            print_json(&value)?;
        }
        Command::Replay { now } => {
            let value = if now {
                post_json(&client, &server, "/replay", &json!({})).await?
            } else {
                get_json(&client, &server, "/replay").await?
            };
            print_json(&value)?;
        }
        Command::Capabilities { refresh } => {
            let value = if refresh {
                post_json(&client, &server, "/capabilities/refresh", &json!({})).await?
            } else {
                get_json(&client, &server, "/capabilities").await?
            };
            print_json(&value)?;
        }
        Command::Ask {
            code,
            question,
            subject,
            context,
        } => {
            let context: Value = serde_json::from_str(&context)?;
            let path = if code { "/ask/code" } else { "/ask" };
            let value = post_json(
                &client,
                &server,
                path,
                &json!({
                    "question": question,
                    "subject": subject,
                    "context": context,
                }),
            )
            .await?;
            print_json(&value)?;
        }
        Command::Plan { command } => run_plan(&client, &server, command).await?,
        Command::Tools { command } => run_tools(&client, &server, command).await?,
        Command::Memory { command } => run_memory(&client, &server, command).await?,
        Command::Jailgun { command } => run_jailgun(&client, &server, command).await?,
        Command::Zyal { command } => run_zyal(&client, &server, command).await?,
        Command::Ecosystem => {
            let value = get_json(&client, &server, "/ecosystem").await?;
            print_json(&value)?;
        }
    }

    Ok(())
}

async fn run_jailgun(
    client: &reqwest::Client,
    server: &str,
    command: JailgunCommand,
) -> Result<()> {
    match command {
        JailgunCommand::Setup {
            url,
            token,
            allowed_urls,
            env_out,
        } => {
            let value = post_json(
                client,
                server,
                "/jailgun/setup",
                &json!({
                    "url": url,
                    "token": token,
                    "allowedUrls": allowed_urls,
                }),
            )
            .await?;
            if let Some(path) = env_out {
                write_jailgun_env_fragment(&path, &url, &token, &allowed_urls)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "status": "written",
                        "envOut": path,
                        "registration": value["registration"],
                    }))?
                );
            } else {
                print_json(&value)?;
            }
        }
        JailgunCommand::Status => {
            let value = get_json(client, server, "/jailgun/status").await?;
            print_json(&value)?;
        }
        JailgunCommand::Doctor => {
            let value = get_json(client, server, "/jailgun/status").await?;
            print_json(&value)?;
            if !value["tokenPresent"].as_bool().unwrap_or(false) {
                anyhow::bail!("Jailgun token is not registered with JMCP");
            }
            if !value["mcpReachable"].as_bool().unwrap_or(false) {
                anyhow::bail!("Jailgun MCP endpoint is not reachable");
            }
        }
    }
    Ok(())
}

async fn run_plan(client: &reqwest::Client, server: &str, command: PlanCommand) -> Result<()> {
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

async fn run_tools(client: &reqwest::Client, server: &str, command: ToolCommand) -> Result<()> {
    match command {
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
        ToolCommand::Call { id, input, reason } => {
            let input: Value = serde_json::from_str(&input)?;
            let value = post_json(
                client,
                server,
                &format!("/tools/{id}/call"),
                &json!({ "input": input, "reason": reason }),
            )
            .await?;
            print_json(&value)?;
        }
    }

    Ok(())
}

async fn run_memory(client: &reqwest::Client, server: &str, command: MemoryCommand) -> Result<()> {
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

fn write_jailgun_env_fragment(
    path: &Path,
    url: &str,
    token: &str,
    allowed_urls: &[String],
) -> Result<()> {
    ensure_safe_env_out_path(path)?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let contents = format!(
        "export JMCP_JAILGUN_URL={}\nexport JMCP_JAILGUN_ALLOWED_URLS={}\nexport JMCP_JAILGUN_TOKEN={}\n",
        shell_quote(url),
        shell_quote(&allowed_urls.join(",")),
        shell_quote(token)
    );
    fs::write(path, contents).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

fn ensure_safe_env_out_path(path: &Path) -> Result<()> {
    let Some(repo_root) = git_repo_root()? else {
        return Ok(());
    };
    let absolute = absolute_path(path)?;
    if !absolute.starts_with(&repo_root) {
        return Ok(());
    }
    let relative = absolute
        .strip_prefix(&repo_root)
        .unwrap_or(&absolute)
        .to_path_buf();
    if git_status(&repo_root, ["ls-files", "--error-unmatch"], &relative)? {
        anyhow::bail!(
            "refusing to write env file to tracked repo path: {}",
            path.display()
        );
    }
    if !git_status(&repo_root, ["check-ignore", "-q"], &relative)? {
        anyhow::bail!(
            "refusing to write env file to non-ignored repo path: {}",
            path.display()
        );
    }
    Ok(())
}

fn git_repo_root() -> Result<Option<PathBuf>> {
    let output = ProcessCommand::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("checking git repository root")?;
    if !output.status.success() {
        return Ok(None);
    }
    let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if root.is_empty() {
        Ok(None)
    } else {
        Ok(Some(PathBuf::from(root)))
    }
}

fn git_status<const N: usize>(repo_root: &Path, args: [&str; N], path: &Path) -> Result<bool> {
    let output = ProcessCommand::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .arg(path)
        .output()
        .context("checking git path safety")?;
    Ok(output.status.success())
}

fn absolute_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_handles_single_quotes() {
        assert_eq!(shell_quote("abc'def"), "'abc'\"'\"'def'");
    }

    #[test]
    fn writes_env_fragment_outside_repo() {
        let dir = std::env::temp_dir().join(format!("jmcpctl-jailgun-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("jailgun.env");

        write_jailgun_env_fragment(
            &path,
            "http://127.0.0.1:8787",
            "secret-token",
            &["http://127.0.0.1:8787".to_owned()],
        )
        .unwrap();

        let contents = fs::read_to_string(&path).unwrap();
        assert!(contents.contains("JMCP_JAILGUN_URL"));
        assert!(contents.contains("JMCP_JAILGUN_TOKEN='secret-token'"));
        let _ = fs::remove_dir_all(dir);
    }
}

async fn run_zyal(client: &reqwest::Client, server: &str, command: ZyalCommand) -> Result<()> {
    match command {
        ZyalCommand::Status => {
            let value = get_json(client, server, "/zyal/status").await?;
            print_json(&value)?;
        }
    }

    Ok(())
}
