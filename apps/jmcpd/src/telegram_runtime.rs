use anyhow::Result;
use chrono::Duration as ChronoDuration;
use jmcp_app::AppState;
use jmcp_approval_telegram::{
    render_prompt, TelegramApprovalChallenge, TelegramBotClient, TelegramConfig, TelegramMessage,
};
use jmcp_domain::ApprovalDecision;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

use crate::telegram_helpers::{
    decide_from_telegram, emit_structured_event, status_from_telegram, submit_from_telegram,
};
use crate::voice_runtime::{handle_voice_message, VoiceContext};

pub(crate) async fn telegram_poll_loop(
    config: TelegramConfig,
    state: AppState,
    offset_file: PathBuf,
    voice: Option<VoiceContext>,
) -> Result<()> {
    let client = TelegramBotClient::new(config);
    let mut offset = read_telegram_offset(&offset_file)?;
    loop {
        let updates = match client.get_updates(offset, 25).await {
            Ok(updates) => updates,
            Err(_) => {
                emit_structured_event(
                    "warn",
                    "telegram.poll.failed",
                    json!({
                        "operation": "getUpdates",
                        "offset": offset,
                        "retryInSeconds": 5,
                    }),
                );
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        for update in updates {
            let next_offset = update.update_id + 1;
            if persist_telegram_offset(&offset_file, next_offset).is_err() {
                emit_structured_event(
                    "error",
                    "telegram.offset.persist.failed",
                    json!({
                        "updateId": update.update_id,
                        "nextOffset": next_offset,
                    }),
                );
                tokio::time::sleep(Duration::from_secs(5)).await;
                break;
            }
            emit_structured_event(
                "info",
                "telegram.offset.persisted",
                json!({
                    "updateId": update.update_id,
                    "offset": next_offset,
                }),
            );
            offset = Some(next_offset);
            if let Some(message) = update.message {
                if handle_telegram_message(&client, &state, message, voice.as_ref())
                    .await
                    .is_err()
                {
                    emit_structured_event(
                        "error",
                        "telegram.message.failed",
                        json!({
                            "updateId": update.update_id,
                            "operation": "handleMessage",
                        }),
                    );
                }
            }
        }
    }
}

pub(crate) fn read_telegram_offset(path: &Path) -> Result<Option<i64>> {
    if !path.exists() {
        return Ok(None);
    }
    let contents = std::fs::read_to_string(path)?;
    let trimmed = contents.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(Some(trimmed.parse()?))
}

pub(crate) fn persist_telegram_offset(path: &Path, offset: i64) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, offset.to_string())?;
    Ok(())
}

pub(crate) async fn handle_telegram_message(
    client: &TelegramBotClient,
    state: &AppState,
    message: TelegramMessage,
    voice: Option<&VoiceContext>,
) -> Result<()> {
    let Some(user) = message.from.as_ref() else {
        return Ok(());
    };
    if !client.config().is_allowed(user.id, message.chat.id) {
        let _ = client
            .send_message(
                message.chat.id,
                "JMCP: this Telegram user or chat is not allowed.",
            )
            .await;
        return Ok(());
    }

    // Inbound voice note -> ASR -> risk-scored spoken approval (before the
    // text-only early return, since voice messages carry no text).
    if let Some(note) = message.voice.as_ref() {
        if let Some(voice) = voice {
            handle_voice_message(client, state, voice, message.chat.id, user.id, note).await;
        } else {
            let _ = client
                .send_message(
                    message.chat.id,
                    "JMCP voice handling is disabled. Start jmcpd with --telegram-voice.",
                )
                .await;
        }
        return Ok(());
    }

    let Some(text) = message.text.as_deref() else {
        return Ok(());
    };
    if text == "/start" || text == "/help" {
        client
            .send_message(
                message.chat.id,
                "JMCP commands: /submit <subject> <kind> <json>, /status <work_order_id>, /approve <token>, /deny <token>.",
            )
            .await?;
        emit_structured_event(
            "info",
            "telegram.message.handled",
            json!({
                "action": "help",
                "chatId": message.chat.id,
                "userId": user.id,
            }),
        );
        return Ok(());
    }

    if let Some(rest) = text.strip_prefix("/submit ") {
        handle_submit(client, state, message.chat.id, user.id, voice, rest).await?;
        return Ok(());
    }

    if let Some(rest) = text.strip_prefix("/status ") {
        let response = match Uuid::parse_str(rest.trim()) {
            Ok(id) => status_from_telegram(state, id),
            Err(_) => "JMCP status rejected: invalid work order id.".to_owned(),
        };
        client.send_message(message.chat.id, &response).await?;
        emit_structured_event(
            "info",
            "telegram.message.handled",
            json!({
                "action": "status",
                "chatId": message.chat.id,
                "userId": user.id,
            }),
        );
        return Ok(());
    }

    if let Some(token) = text.strip_prefix("/approve ") {
        handle_decision(
            client,
            state,
            message.chat.id,
            user.id,
            token,
            ApprovalDecision::Approved,
            "approve",
        )
        .await?;
        return Ok(());
    }

    if let Some(token) = text.strip_prefix("/deny ") {
        handle_decision(
            client,
            state,
            message.chat.id,
            user.id,
            token,
            ApprovalDecision::Rejected,
            "deny",
        )
        .await?;
    }
    Ok(())
}

async fn handle_submit(
    client: &TelegramBotClient,
    state: &AppState,
    chat_id: i64,
    user_id: i64,
    voice: Option<&VoiceContext>,
    rest: &str,
) -> Result<()> {
    let mut parts = rest.splitn(3, ' ');
    let subject = parts.next();
    let kind = parts.next();
    let payload = parts.next().unwrap_or("{}");
    let response = match (subject, kind) {
        (Some(subject), Some(kind)) => submit_from_telegram(state, subject, kind, payload),
        _ => Err(anyhow::anyhow!(
            "usage: /submit <tenant/service/entity> <kind> <json>"
        )),
    };
    match response {
        Ok(work_order) => {
            let challenge = state.create_telegram_approval_challenge(
                work_order.id,
                user_id,
                chat_id,
                Some(ChronoDuration::minutes(15)),
            )?;
            let tg_challenge = TelegramApprovalChallenge {
                work_order_id: work_order.id,
                approver_user_id: user_id,
                token: challenge.token,
                expires_at: challenge.challenge.expires_at,
            };
            // Remember the plaintext token (in memory only) so a later voice
            // note from this approver can be validated + applied.
            if let Some(voice) = voice {
                voice.book.remember(tg_challenge.clone());
            }
            let prompt = render_prompt(&tg_challenge);
            client
                .send_message(
                    chat_id,
                    &format!("JMCP work order submitted: {}\n{prompt}", work_order.id),
                )
                .await?;
            emit_structured_event(
                "info",
                "telegram.message.handled",
                json!({
                    "action": "submit",
                    "chatId": chat_id,
                    "userId": user_id,
                    "workOrderId": work_order.id,
                    "result": "accepted",
                }),
            );
        }
        Err(err) => {
            let message_text = if err.downcast_ref::<serde_json::Error>().is_some() {
                "JMCP submit rejected: malformed JSON payload."
            } else {
                "JMCP submit rejected; check subject, kind, and payload."
            };
            emit_structured_event(
                "warn",
                "telegram.submit.rejected",
                json!({
                    "action": "submit",
                    "chatId": chat_id,
                    "userId": user_id,
                    "result": "rejected",
                    "reason": message_text,
                }),
            );
            emit_structured_event(
                "info",
                "telegram.message.handled",
                json!({
                    "action": "submit",
                    "chatId": chat_id,
                    "userId": user_id,
                    "result": "rejected",
                }),
            );
            client.send_message(chat_id, message_text).await?;
        }
    }
    Ok(())
}

async fn handle_decision(
    client: &TelegramBotClient,
    state: &AppState,
    chat_id: i64,
    user_id: i64,
    token: &str,
    decision: ApprovalDecision,
    action: &str,
) -> Result<()> {
    let response = decide_from_telegram(state, token, user_id, chat_id, decision);
    client.send_message(chat_id, &response).await?;
    emit_structured_event(
        "info",
        "telegram.message.handled",
        json!({
            "action": action,
            "chatId": chat_id,
            "userId": user_id,
        }),
    );
    Ok(())
}
