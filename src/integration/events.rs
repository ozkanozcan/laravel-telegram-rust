use serde_json::Value;

use crate::webhook::Update;

/// Dispatched by the [`TelegramWebhook::route`](super::TelegramWebhook::route) handler for every
/// verified update, after the bot's commands ran, and by `telegram:poll` for every polled update
/// (`UpdateWasReceived`).
///
/// Listen to it with `#[listener] async fn on_update(event: Event<TelegramUpdateReceived>)`. A
/// listener error answers `500`, so Telegram delivers the update again.
#[derive(Debug, Clone)]
pub struct TelegramUpdateReceived {
    /// The name of the bot that received the update.
    pub bot: String,
    /// The update.
    pub update: Update,
}

/// Dispatched by the `telegram` notification channel when a message cannot be sent, before the
/// error is returned (`NotificationFailed` with the PHP package's `to`, `request` and
/// `exception` data).
#[derive(Debug, Clone)]
pub struct TelegramNotificationFailed {
    /// The bot name the message asked for, `None` for the default bot.
    pub bot: Option<String>,
    /// The chat the message was for, when it could be resolved (`to`).
    pub to: Option<String>,
    /// The method the message is sent with, for example `sendMessage`.
    pub method: &'static str,
    /// The request payload, without `chat_id` (`request`).
    pub request: Value,
    /// The error message (`exception`).
    pub error: String,
    /// The Telegram error code, for errors Telegram answered.
    pub code: Option<i64>,
}
