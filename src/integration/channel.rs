use ::laravel::notification;

use crate::bot::TelegramBot;
use crate::message::TelegramMessage;

/// Telegram's limit for the text of one message.
const MAX_TEXT_CHARS: usize = 4096;

/// The `telegram` notification channel.
///
/// A notification builds a [`TelegramMessage`] with `#[via(Telegram)]`, and the notifiable
/// implements `Receives<Telegram>` to return its chat. The chat is the message's own
/// [`to`](TelegramMessage::to) override first, then the notifiable's route, then the configured
/// `TELEGRAM_CHAT_ID`. Return `Some(Telegram::DEFAULT_ROUTE.to_owned())` from `route` to use the
/// configured chat, or `None` to skip Telegram for that notifiable.
#[derive(Debug, Clone, Copy)]
pub struct Telegram;

impl Telegram {
    /// A route that means "use the configured default chat".
    pub const DEFAULT_ROUTE: &'static str = "";
}

#[notification::channel(name = "telegram")]
impl Telegram {
    async fn send(route: String, message: TelegramMessage) -> ::laravel::Result<()> {
        let bot = ::laravel::resolve::<TelegramBot>().await?;

        bot.deliver(Some(&route), message).await?;

        Ok(())
    }

    fn check(message: &TelegramMessage) -> ::laravel::Result<()> {
        let text = message.get_text().unwrap_or_default();

        if text.is_empty() {
            return Err(::laravel::abort_with(500, "a Telegram message needs text"));
        }

        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(::laravel::abort_with(
                500,
                "a Telegram message holds at most 4,096 characters",
            ));
        }

        Ok(())
    }
}
