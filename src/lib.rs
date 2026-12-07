//! Telegram Bot notifications for [Laravel Rust](https://laravel.com/rust).
//!
//! The crate has two layers:
//!
//! - The **core** does not depend on any framework and compiles with `--no-default-features`:
//!   the [`TelegramBot`] client, every message type ([`TelegramMessage`], [`TelegramFile`],
//!   [`TelegramMediaGroup`], [`TelegramLocation`], [`TelegramVenue`], [`TelegramContact`],
//!   [`TelegramPoll`], [`TelegramDice`], [`TelegramRichMessage`], [`TelegramRichMessageDraft`]),
//!   [`TelegramUpdates`] for long polling, the [`BotsManager`] for several bots, and the
//!   [`commands`] system with the built-in `/help`.
//! - The **`laravel` feature** (on by default) adds the integration in `integration`: config
//!   sections, the `TelegramServiceProvider`, the `telegram` notification channel, the
//!   `TelegramWebhook` handler and route, events, and the `telegram:test`, `telegram:webhook` and
//!   `telegram:poll` commands.
//!
//! The [`webhook`] module receives updates: typed [`Update`] parsing, the secret token check and
//! [`WebhookVerifier`], all framework-independent.
//!
//! The bot token is never logged and is stripped from transport errors.

mod api_response;
mod bot;
pub mod commands;
mod content;
mod error;
mod kinds;
mod manager;
mod media;
mod message;
pub mod messages;
mod options;
mod rich;
mod updates;
pub mod webhook;

#[cfg(feature = "laravel")]
pub mod integration;

pub use api_response::ApiResponse;
pub use bot::{BotConfig, BotInfo, DEFAULT_API_URL, FileInfo, TelegramBot};
pub use commands::{Command, CommandBus, CommandContext, CommandError, CommandRegistry, HelpCommand};
pub use content::TelegramContent;
pub use error::{ApiError, ChannelError, Error, Result};
pub use kinds::{TelegramContact, TelegramDice, TelegramLocation, TelegramPoll, TelegramVenue};
pub use manager::{BotNotFound, BotSettings, BotsManager, BotsManagerBuilder};
pub use media::{FileType, InputFile, TelegramFile, TelegramMediaGroup};
pub use message::{ChatId, InlineButton, MAX_MESSAGE_LENGTH, ParseMode, TelegramMessage, UnknownParseMode, chunk_text};
pub use options::KeyboardButton;
pub use rich::{RichText, TelegramRichMessage, TelegramRichMessageDraft};
pub use updates::TelegramUpdates;
pub use webhook::{
    CallbackAnswer, SECRET_TOKEN_HEADER, Update, UpdateKind, WebhookConfig, WebhookError, WebhookInfo, WebhookVerifier,
    verify_secret_token,
};

#[cfg(feature = "laravel")]
pub use integration::{
    BotEntry, Telegram, TelegramBotsConfig, TelegramConfig, TelegramNotificationFailed, TelegramRoute,
    TelegramServiceProvider, TelegramUpdateReceived, TelegramWebhook, TelegramWebhookConfig,
};
