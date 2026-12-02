//! Telegram Bot notifications for [Laravel Rust](https://laravel.com/rust).
//!
//! The crate has two layers:
//!
//! - The **core** ([`TelegramBot`], [`TelegramMessage`], [`Error`]) does not depend on any
//!   framework and compiles with `--no-default-features`.
//! - The **`laravel` feature** (on by default) adds the integration in [`integration`]: a config
//!   section, the [`TelegramServiceProvider`], the `telegram` notification channel and the
//!   `telegram:test` command.
//!
//! The bot token is never logged and is stripped from transport errors.

mod bot;
mod error;
mod message;
pub mod messages;

#[cfg(feature = "laravel")]
pub mod integration;

pub use bot::{BotConfig, BotInfo, DEFAULT_API_URL, TelegramBot};
pub use error::{ApiError, ChannelError, Error, Result};
pub use message::{ChatId, InlineButton, ParseMode, TelegramMessage, UnknownParseMode};

#[cfg(feature = "laravel")]
pub use integration::{Telegram, TelegramConfig, TelegramServiceProvider};
