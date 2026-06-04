use anyhow::Result;

use crate::telegram::{telegram_discover_ids, telegram_doctor};
use crate::voice_demo::VoiceDemo;
use crate::{TelegramCommand, VoiceDemoCommand};

pub(super) async fn run_telegram(command: TelegramCommand) -> Result<()> {
    match command {
        TelegramCommand::Doctor {
            env_file,
            offset_file,
        } => telegram_doctor(env_file, offset_file).await?,
        TelegramCommand::DiscoverIds { env_file } => telegram_discover_ids(env_file).await?,
        TelegramCommand::VoiceDemo { command } => run_voice_demo(command).await?,
    }

    Ok(())
}

async fn run_voice_demo(command: VoiceDemoCommand) -> Result<()> {
    match command {
        VoiceDemoCommand::Discover { env_file } => {
            let demo = VoiceDemo::from_env_file(env_file)?;
            let result = demo.discover().await?;
            println!("updates: {}", result.update_count);
            for chat_id in result.chat_ids {
                println!("  chat_id={chat_id}");
            }
        }
        VoiceDemoCommand::Send {
            env_file,
            chat_id,
            text,
        } => {
            let demo = VoiceDemo::from_env_file(env_file)?;
            let result = demo.send(chat_id, &text).await?;
            println!(
                "[send] sendVoice message_id={} bytes={} chars={}",
                result.message_id, result.bytes, result.chars
            );
        }
        VoiceDemoCommand::Listen {
            env_file,
            reply_voice,
            seconds,
        } => {
            let demo = VoiceDemo::from_env_file(env_file)?;
            println!(
                "[listen] waiting up to {seconds}s for a voice note... send one to the bot now."
            );
            match demo.listen(reply_voice, seconds).await? {
                Some(result) => {
                    println!(
                        "[recv] voice_duration={} -> ASR: {:?}",
                        format_voice_duration(result.voice_duration),
                        result.transcript
                    );
                    println!(
                        "[recv] replied_to_chat_id={} voice_reply={}",
                        result.chat_id, result.reply_voice_sent
                    );
                }
                None => {
                    println!("[listen] timed out with no voice note.");
                }
            }
        }
    }

    Ok(())
}

fn format_voice_duration(duration: Option<i64>) -> String {
    match duration {
        Some(seconds) => format!("{seconds}s"),
        None => "not-measured".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::format_voice_duration;

    #[test]
    fn formats_measured_voice_duration() {
        assert_eq!(format_voice_duration(Some(7)), "7s");
    }

    #[test]
    fn formats_unmeasured_voice_duration() {
        assert_eq!(format_voice_duration(None), "not-measured");
    }
}
