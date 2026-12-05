use ::laravel::notification::Receives;

use super::channel::Telegram;
use crate::message::ChatId;

/// A notifiable that is only a Telegram chat, for on-demand notifications
/// (`Notification::route('telegram', $chatId)`).
///
/// ```ignore
/// notification::to(&TelegramRoute::new(-1001234567)).send(InvoicePaid { id: 7 }).await?;
/// ```
///
/// The notification implements its `#[via(Telegram)]` method for `TelegramRoute`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelegramRoute {
    chat: String,
}

impl TelegramRoute {
    /// A route to this chat id or `@channelname`.
    #[must_use]
    pub fn new(chat: impl Into<ChatId>) -> Self {
        Self {
            chat: chat.into().to_string(),
        }
    }

    /// A route to the configured `TELEGRAM_CHAT_ID`.
    #[must_use]
    pub fn default_chat() -> Self {
        Self {
            chat: Telegram::DEFAULT_ROUTE.to_owned(),
        }
    }

    /// The chat, empty for the configured default.
    #[must_use]
    pub fn chat(&self) -> &str {
        &self.chat
    }
}

impl Receives<Telegram> for TelegramRoute {
    fn route(&self) -> Option<String> {
        Some(self.chat.clone())
    }
}
