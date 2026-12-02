use ::laravel::console::{Console, command};
use ::laravel::container::Inject;

use crate::bot::TelegramBot;
use crate::message::{ChatId, TelegramMessage};

const DEFAULT_TEST_MESSAGE: &str =
    "\u{2705} <b>Laravel Telegram Notifier</b>\nYour bot is configured correctly and ready to send notifications.";

/// Send a test message to verify your Telegram bot configuration.
#[command("telegram:test")]
pub async fn telegram_test(
    /// Override the chat_id from config.
    #[arg(long = "chat_id")]
    chat_id: Option<String>,
    /// Custom test message.
    #[arg(long)]
    message: Option<String>,
    console: &mut Console,
    bot: Inject<TelegramBot>,
) -> u8 {
    console.info("Testing Telegram bot connection...");

    match bot.get_me().await {
        Ok(me) => {
            console.new_line();
            console.line(format!(
                "Bot Username: @{}",
                me.username.as_deref().unwrap_or("unknown")
            ));
            console.line(format!(
                "Bot Name: {}",
                if me.first_name.is_empty() {
                    "unknown"
                } else {
                    &me.first_name
                }
            ));
            console.line(format!("Bot ID: {}", me.id));
            console.new_line();
        }
        Err(error) => {
            console.error(format!("Could not connect to Telegram API: {error}"));

            return 1;
        }
    }

    let chat_id = chat_id
        .filter(|chat_id| !chat_id.is_empty())
        .map(|chat_id| ChatId::parse(&chat_id))
        .or_else(|| bot.config().chat_id.clone());

    let Some(chat_id) = chat_id else {
        console.warn(
            "No chat_id provided. Set TELEGRAM_CHAT_ID in your .env or pass --chat_id option. Skipping message send.",
        );

        return 0;
    };

    let text = message
        .filter(|message| !message.is_empty())
        .unwrap_or_else(|| DEFAULT_TEST_MESSAGE.to_owned());

    match bot
        .send_message(chat_id.clone(), TelegramMessage::create(text).html())
        .await
    {
        Ok(_) => {
            console.success(format!("Test message sent to chat_id [{chat_id}] successfully!"));

            0
        }
        Err(error) => {
            console.error(format!("Failed to send test message: {error}"));

            1
        }
    }
}
