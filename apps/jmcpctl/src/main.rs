use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

mod commands;
mod doctor;
mod telegram;
mod voice_demo;

const DEFAULT_API_URL: &str = "http://127.0.0.1:18877";

#[derive(Debug, Parser)]
struct Args {
    #[arg(long, env = "JMCP_API_URL", default_value = DEFAULT_API_URL)]
    server: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Health,
    Doctor {
        #[command(subcommand)]
        command: DoctorCommand,
    },
    Telegram {
        #[command(subcommand)]
        command: TelegramCommand,
    },
    Submit {
        subject: String,
        kind: String,
        #[arg(long, default_value = "{}")]
        payload: String,
    },
    Approve {
        token: String,
        #[arg(long, default_value = "local")]
        approver: String,
    },
    Deny {
        token: String,
        #[arg(long, default_value = "local")]
        approver: String,
    },
    WorkOrders,
    Evidence,
    Replay {
        #[arg(long)]
        now: bool,
    },
    Probe {
        #[command(subcommand)]
        command: ProbeCommand,
    },
    Capabilities {
        #[arg(long)]
        refresh: bool,
    },
    Ask {
        #[arg(long)]
        code: bool,
        question: String,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long, default_value = "{}")]
        context: String,
    },
    Plan {
        #[command(subcommand)]
        command: PlanCommand,
    },
    Tools {
        #[command(subcommand)]
        command: ToolCommand,
    },
    Memory {
        #[command(subcommand)]
        command: MemoryCommand,
    },
    Jailgun {
        #[command(subcommand)]
        command: JailgunCommand,
    },
    Zyal {
        #[command(subcommand)]
        command: ZyalCommand,
    },
    Ecosystem,
    List,
}

#[derive(Debug, Subcommand)]
enum DoctorCommand {
    Env,
}

#[derive(Debug, Subcommand)]
enum TelegramCommand {
    Doctor {
        #[arg(long, env = "JMCP_TELEGRAM_ENV", default_value = "telegram.env")]
        env_file: PathBuf,
        #[arg(
            long,
            env = "JMCP_TELEGRAM_OFFSET_FILE",
            default_value = "jmcp.telegram.offset"
        )]
        offset_file: PathBuf,
    },
    DiscoverIds {
        #[arg(long, env = "JMCP_TELEGRAM_ENV", default_value = "telegram.env")]
        env_file: PathBuf,
    },
    VoiceDemo {
        #[command(subcommand)]
        command: VoiceDemoCommand,
    },
}

#[derive(Debug, Subcommand)]
enum PlanCommand {
    List,
    Create {
        title: String,
        objective: String,
        #[arg(long = "step")]
        steps: Vec<String>,
        #[arg(long)]
        risk_tier: Option<String>,
    },
    Execute {
        id: String,
    },
    Cancel {
        id: String,
    },
}

#[derive(Debug, Subcommand)]
enum ToolCommand {
    List,
    Inspect {
        id: String,
    },
    DryRun {
        id: String,
        #[arg(long, default_value = "{}")]
        input: String,
        #[arg(long)]
        reason: Option<String>,
    },
    Call {
        id: String,
        #[arg(long, default_value = "{}")]
        input: String,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ProbeCommand {
    All,
}

#[derive(Debug, Subcommand)]
enum MemoryCommand {
    Query {
        query: String,
        #[arg(long)]
        scope: Option<String>,
        #[arg(long)]
        limit: Option<usize>,
    },
    Propose {
        #[arg(long)]
        payload: String,
    },
}

#[derive(Debug, Subcommand)]
enum JailgunCommand {
    Setup {
        #[arg(long)]
        url: String,
        #[arg(long)]
        token: String,
        #[arg(long = "allowed-url", required = true)]
        allowed_urls: Vec<String>,
        #[arg(long)]
        env_out: Option<PathBuf>,
    },
    Status,
    Doctor,
}

#[derive(Debug, Subcommand)]
enum ZyalCommand {
    Status,
}

#[derive(Debug, Subcommand)]
enum VoiceDemoCommand {
    Discover {
        #[arg(long, env = "JMCP_TELEGRAM_ENV", default_value = "telegram.env")]
        env_file: PathBuf,
    },
    Send {
        #[arg(long, env = "JMCP_TELEGRAM_ENV", default_value = "telegram.env")]
        env_file: PathBuf,
        chat_id: i64,
        text: String,
    },
    Listen {
        #[arg(long, env = "JMCP_TELEGRAM_ENV", default_value = "telegram.env")]
        env_file: PathBuf,
        #[arg(long)]
        reply_voice: bool,
        #[arg(long, default_value_t = 60)]
        seconds: u64,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    commands::run(args).await
}
