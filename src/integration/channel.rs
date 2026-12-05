use ::laravel::notification;

use super::events::TelegramNotificationFailed;
use crate::bot::TelegramBot;
use crate::content::TelegramContent;
use crate::manager::BotsManager;

/// The `telegram` notification channel.
///
/// A notification builds any message type with `#[via(Telegram)]` (a [`TelegramMessage`],
/// [`TelegramFile`], [`TelegramPoll`], ... which convert into [`TelegramContent`]), and the
/// notifiable implements `Receives<Telegram>` to return its chat. The chat is the message's own
/// `to` override first, then the notifiable's route, then the configured `TELEGRAM_CHAT_ID`.
/// Return `Some(Telegram::DEFAULT_ROUTE.to_owned())` from `route` to use the configured chat, or
/// `None` to skip Telegram for that notifiable.
///
/// A message with `.bot(name)` goes through that bot of the [`BotsManager`], one with
/// `.token(..)` through a client with that token. A message whose `send_when` condition is false
/// is skipped. When sending fails, [`TelegramNotificationFailed`] is dispatched and the error
/// returned.
///
/// [`TelegramMessage`]: crate::TelegramMessage
/// [`TelegramFile`]: crate::TelegramFile
/// [`TelegramPoll`]: crate::TelegramPoll
#[derive(Debug, Clone, Copy)]
pub struct Telegram;

impl Telegram {
    /// A route that means "use the configured default chat".
    pub const DEFAULT_ROUTE: &'static str = "";
}

#[notification::channel(name = "telegram")]
impl Telegram {
    async fn send(route: String, message: TelegramContent) -> ::laravel::Result<()> {
        if !message.can_send() {
            return Ok(());
        }

        let bot = if message.get_bot().is_none() && message.get_token().is_none() {
            (*::laravel::resolve::<TelegramBot>().await?).clone()
        } else {
            ::laravel::resolve::<BotsManager>().await?.bot_for(&message)?
        };

        let to = bot.resolve_chat(Some(&route), &message).ok();
        let failed = TelegramNotificationFailed {
            bot: message.get_bot().map(str::to_owned),
            to: to.as_ref().map(ToString::to_string),
            method: message.method(),
            request: message.payload(),
            error: String::new(),
            code: None,
        };

        if let Err(error) = bot.deliver_content(Some(&route), message).await {
            let event = TelegramNotificationFailed {
                error: error.to_string(),
                code: error.telegram_error_code(),
                ..failed
            };

            if let Err(dispatch) = ::laravel::event::dispatch(event).await {
                tracing::error!(error = %dispatch, "[LaravelTelegram] A TelegramNotificationFailed listener failed");
            }

            return Err(error.into());
        }

        Ok(())
    }

    fn check(message: &TelegramContent) -> ::laravel::Result<()> {
        message.check().map_err(|problem| ::laravel::abort_with(500, problem))
    }
}
