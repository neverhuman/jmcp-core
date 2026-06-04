use anyhow::{Context, Result};
use jmcp_adapter_speech::{AsrClient, AudioFormat, TtsClient};
use jmcp_approval_telegram::{TelegramBotClient, TelegramConfig};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "voice_demo_tests.rs"]
mod tests;

/// Rust replacement for the old Python Telegram voice demo.
///
/// The demo keeps the same three behaviors:
/// - discover Telegram updates and report chat ids;
/// - synthesize text to OGG/Opus and upload it via `sendVoice`;
/// - wait for a voice note, download it, transcribe it, and reply.
pub(crate) struct VoiceDemo {
    telegram: TelegramBotClient,
    asr: AsrClient,
    tts: TtsClient,
}

/// Result of the `discover` subcommand.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct DiscoverResult {
    pub update_count: usize,
    pub chat_ids: BTreeSet<i64>,
}

/// Result of the `send` subcommand.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VoiceSendResult {
    pub message_id: i64,
    pub bytes: usize,
    pub chars: usize,
}

/// Result of the `listen` subcommand when a voice note is received.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ListenResult {
    pub chat_id: i64,
    pub voice_duration: Option<i64>,
    pub transcript: String,
    pub reply_voice_sent: bool,
}

impl VoiceDemo {
    pub(crate) fn new(telegram: TelegramBotClient, asr: AsrClient, tts: TtsClient) -> Self {
        Self { telegram, asr, tts }
    }

    pub(crate) fn from_env_file(path: impl AsRef<Path>) -> Result<Self> {
        let config = TelegramConfig::from_env_file_for_setup(path)?;
        Ok(Self::new(
            TelegramBotClient::new(config),
            AsrClient::from_env(),
            TtsClient::from_env(),
        ))
    }

    pub(crate) async fn discover(&self) -> Result<DiscoverResult> {
        let updates = self.telegram.get_updates(None, 0).await?;
        let mut chat_ids = BTreeSet::new();
        for update in &updates {
            if let Some(message) = &update.message {
                chat_ids.insert(message.chat.id);
            }
        }
        Ok(DiscoverResult {
            update_count: updates.len(),
            chat_ids,
        })
    }

    pub(crate) async fn send(&self, chat_id: i64, text: &str) -> Result<VoiceSendResult> {
        let ogg = self
            .tts
            .synthesize_as(text, None, None, AudioFormat::OggOpus)
            .await
            .context("synthesize Telegram voice note")?;
        let bytes = ogg.len();
        let message = self
            .telegram
            .send_voice(chat_id, ogg, Some("JMCP voice"))
            .await
            .context("send Telegram voice note")?;
        Ok(VoiceSendResult {
            message_id: message.message_id,
            bytes,
            chars: text.chars().count(),
        })
    }

    pub(crate) async fn listen(
        &self,
        reply_voice: bool,
        seconds: u64,
    ) -> Result<Option<ListenResult>> {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        let mut offset = None;

        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }

            let poll_seconds = remaining.as_secs().clamp(1, 20);
            let updates = self.telegram.get_updates(offset, poll_seconds).await?;
            for update in updates {
                offset = Some(update.update_id + 1);
                let Some(message) = update.message else {
                    continue;
                };
                let Some(voice) = message.voice else {
                    continue;
                };

                let chat_id = message.chat.id;
                let audio = self
                    .telegram
                    .download_voice(&voice.file_id)
                    .await
                    .context("download Telegram voice note")?;
                let transcription = self
                    .asr
                    .transcribe(audio, Some("en"))
                    .await
                    .context("transcribe Telegram voice note")?;
                let transcript = transcription.text;
                self.telegram
                    .send_message(chat_id, &format!("I heard: {transcript}"))
                    .await
                    .context("send text reply")?;

                let reply_voice_sent = if reply_voice && !transcript.is_empty() {
                    let reply = self
                        .tts
                        .synthesize_as(
                            &format!("You said: {transcript}"),
                            None,
                            None,
                            AudioFormat::OggOpus,
                        )
                        .await
                        .context("synthesize voice reply")?;
                    self.telegram
                        .send_voice(chat_id, reply, Some("JMCP voice"))
                        .await
                        .context("send voice reply")?;
                    true
                } else {
                    false
                };

                return Ok(Some(ListenResult {
                    chat_id,
                    voice_duration: Some(voice.duration),
                    transcript,
                    reply_voice_sent,
                }));
            }
        }

        Ok(None)
    }
}
