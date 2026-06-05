use anyhow::Result;
use chrono::Duration as ChronoDuration;
use clap::Parser;
use jmcp_api::router;
use jmcp_app::AppState;
use jmcp_store::SqliteStore;
use serde_json::json;
use std::{net::SocketAddr, path::PathBuf, time::Duration};

use crate::dispatch_loop::{dispatcher_loop, DispatcherConfig};
use crate::telegram_helpers::emit_structured_event;
use crate::telegram_runtime::telegram_poll_loop;
use crate::voice_approval::VoiceChallengeBook;
use crate::voice_runtime::VoiceContext;

const DEFAULT_API_BIND: &str = "127.0.0.1:18877";
const JERYU_PROTECTED_PORTS: &[u16] = &[2224, 8787, 8799, 8929, 18787, 18788, 19800];

#[derive(Debug, Parser)]
struct Args {
    #[arg(long, env = "JMCP_API_BIND", default_value = DEFAULT_API_BIND)]
    listen: SocketAddr,
    #[arg(long, default_value = "jmcp.db")]
    database: String,
    #[arg(long, env = "JMCP_TELEGRAM_POLL", default_value_t = false)]
    telegram_poll: bool,
    #[arg(long, env = "JMCP_TELEGRAM_ENV", default_value = "telegram.env")]
    telegram_env: PathBuf,
    #[arg(
        long,
        env = "JMCP_TELEGRAM_OFFSET_FILE",
        default_value = "jmcp.telegram.offset"
    )]
    telegram_offset_file: PathBuf,
    /// Handle inbound voice notes (ASR) and risk-scored spoken approvals; requires the speech daemon.
    #[arg(long, env = "JMCP_TELEGRAM_VOICE", default_value_t = false)]
    telegram_voice: bool,
    /// Also speak replies back as Telegram voice notes (TTS).
    #[arg(long, env = "JMCP_TELEGRAM_VOICE_REPLIES", default_value_t = true)]
    telegram_voice_replies: bool,
    /// Enable the microtask dispatch loop (executes queued evidence-only microtasks).
    #[arg(long, env = "JMCP_DISPATCHER", default_value_t = false)]
    dispatcher_enabled: bool,
    /// Seconds between dispatch sweeps.
    #[arg(long, env = "JMCP_DISPATCHER_POLL_SECS", default_value_t = 30)]
    dispatcher_poll_secs: u64,
    /// Autonomously generate a deduped repo-refresh audit microtask per --dispatcher-repo each tick.
    #[arg(long, env = "JMCP_DISPATCHER_GENERATE", default_value_t = false)]
    dispatcher_generate: bool,
    /// Repository path the autonomous generator audits (repeatable; empty = generate nothing).
    #[arg(long = "dispatcher-repo")]
    dispatcher_repos: Vec<String>,
}

pub(crate) async fn run_from_env() -> Result<()> {
    run(Args::parse()).await
}

async fn run(args: Args) -> Result<()> {
    if JERYU_PROTECTED_PORTS.contains(&args.listen.port()) {
        anyhow::bail!(
            "JMCP_API_BIND must not use Jeryu protected port {}",
            args.listen.port()
        );
    }
    if !args.listen.ip().is_loopback() && !allow_non_loopback_bind() {
        anyhow::bail!(
            "JMCP_API_BIND must stay on loopback unless JMCP_ALLOW_NON_LOOPBACK_BIND=1 is set"
        );
    }
    let store = SqliteStore::open(&args.database)?;
    let state = AppState::new(store);
    start_telegram_poll(&args, state.clone())?;
    start_dispatcher(&args, state.clone());
    serve_api(args, state).await
}

fn allow_non_loopback_bind() -> bool {
    std::env::var("JMCP_ALLOW_NON_LOOPBACK_BIND")
        .ok()
        .map(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false)
}

fn start_telegram_poll(args: &Args, state: AppState) -> Result<()> {
    if !args.telegram_poll {
        return Ok(());
    }
    let config = jmcp_approval_telegram::TelegramConfig::from_env_file(&args.telegram_env)?;
    let telegram_offset_file = args.telegram_offset_file.clone();
    let voice = args
        .telegram_voice
        .then(|| VoiceContext::from_env(VoiceChallengeBook::new(), args.telegram_voice_replies));
    tokio::spawn(async move {
        if let Err(err) = telegram_poll_loop(config, state, telegram_offset_file, voice).await {
            emit_structured_event(
                "error",
                "runtime.stopped",
                json!({
                    "component": "telegram",
                    "reason": "poll_loop_failed",
                    "error": err.to_string(),
                }),
            );
        }
    });
    Ok(())
}

fn start_dispatcher(args: &Args, state: AppState) {
    if !args.dispatcher_enabled {
        return;
    }
    let config = DispatcherConfig {
        poll: Duration::from_secs(args.dispatcher_poll_secs.max(1)),
        lease_ttl: ChronoDuration::minutes(15),
        generate: args.dispatcher_generate,
        repos: args.dispatcher_repos.clone(),
    };
    tokio::spawn(async move {
        if let Err(err) = dispatcher_loop(state, config).await {
            emit_structured_event(
                "error",
                "runtime.stopped",
                json!({
                    "component": "dispatcher",
                    "reason": "dispatch_loop_failed",
                    "error": err.to_string(),
                }),
            );
        }
    });
}

async fn serve_api(args: Args, state: AppState) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(args.listen).await?;
    emit_structured_event(
        "info",
        "runtime.started",
        json!({
            "listen": listener.local_addr()?.to_string(),
            "database": args.database,
            "telegramPoll": args.telegram_poll,
        }),
    );
    axum::serve(listener, router(state)).await?;
    Ok(())
}
