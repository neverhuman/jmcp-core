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
const ALLOW_NON_LOOPBACK_ENV: &str = "JMCP_ALLOW_NON_LOOPBACK_BIND";

/// Validate a resolved bind address against JMCP's trust boundary.
///
/// Loopback-only is the trust boundary: the resolved bind must be a loopback
/// address (`127.0.0.0/8` or `::1`) unless the operator explicitly opts in to a
/// non-loopback bind via `JMCP_ALLOW_NON_LOOPBACK_BIND=1`. Protected Jeryu ports
/// are always refused regardless of the opt-in.
pub(crate) fn validate_bind(addr: SocketAddr, allow_non_loopback: bool) -> Result<()> {
    if JERYU_PROTECTED_PORTS.contains(&addr.port()) {
        anyhow::bail!(
            "JMCP_API_BIND must not use Jeryu protected port {}",
            addr.port()
        );
    }
    if !addr.ip().is_loopback() && !allow_non_loopback {
        anyhow::bail!(
            "JMCP_API_BIND resolves to non-loopback address {} but loopback-only is the trust boundary; set {}=1 to opt in",
            addr.ip(),
            ALLOW_NON_LOOPBACK_ENV
        );
    }
    Ok(())
}

fn allow_non_loopback_from_env() -> bool {
    std::env::var(ALLOW_NON_LOOPBACK_ENV)
        .map(|v| v == "1")
        .unwrap_or(false)
}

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
    validate_bind(args.listen, allow_non_loopback_from_env())?;
    let store = SqliteStore::open(&args.database)?;
    let state = AppState::new(store);
    start_telegram_poll(&args, state.clone())?;
    start_dispatcher(&args, state.clone());
    start_intel(state.clone());
    serve_api(args, state).await
}

/// Keep the warm intel "fingertips" snapshot current so the voice-brain capsule
/// reads it without rebuilding per turn. Primes once immediately, then refreshes
/// on a cadence (`JMCP_INTEL_REFRESH_SECS`, default 15s). Refresh is infallible
/// (sources degrade rather than error), so this loop has no failure exit.
fn start_intel(state: AppState) {
    tokio::spawn(async move {
        jmcp_intel::refresh(state.clone()).await;
        let interval = intel_refresh_interval();
        loop {
            tokio::time::sleep(interval).await;
            jmcp_intel::refresh(state.clone()).await;
        }
    });
}

fn intel_refresh_interval() -> Duration {
    let parsed = std::env::var("JMCP_INTEL_REFRESH_SECS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|secs| *secs > 0);
    match parsed {
        Some(secs) => Duration::from_secs(secs),
        None => Duration::from_secs(15),
    }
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
