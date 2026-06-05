use anyhow::Result;
use jcp_core::{Envelope, LocalSigner, Subject};
use serde_json::{json, Value};

mod http;
mod jailgun;
mod toolplane;
mod voice;

use crate::doctor::doctor_env;
use crate::{Args, Command, DoctorCommand, ProbeCommand};

use http::{get_json, post_json, print_json};
use jailgun::run_jailgun;
use toolplane::{run_memory, run_plan, run_tools, run_zyal};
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
        Command::Probe { command } => match command {
            ProbeCommand::All => {
                let value = get_json(&client, &server, "/toolplane/readiness").await?;
                print_json(&value)?;
            }
        },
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
