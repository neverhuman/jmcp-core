use anyhow::Result;

mod dispatch_loop;
mod runtime;
mod telegram_helpers;
mod telegram_runtime;
#[cfg(test)]
mod tests;
mod voice_approval;
mod voice_runtime;

#[cfg(test)]
use chrono::Duration as ChronoDuration;
#[cfg(test)]
use jmcp_app::AppState;
#[cfg(test)]
use jmcp_approval_telegram::{TelegramBotClient, TelegramConfig, TelegramMessage};
#[cfg(test)]
use jmcp_store::SqliteStore;
#[cfg(test)]
use uuid::Uuid;

#[cfg(test)]
use telegram_helpers::submit_from_telegram;
#[cfg(test)]
pub(crate) use telegram_runtime::{
    handle_telegram_message, persist_telegram_offset, read_telegram_offset,
};

#[tokio::main]
async fn main() -> Result<()> {
    runtime::run_from_env().await
}
