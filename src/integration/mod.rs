//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local.
//! The core ([`crate::TelegramBot`], [`crate::TelegramMessage`], [`crate::BotsManager`]) never
//! depends on it.

mod channel;
mod command;
mod config;
mod events;
mod provider;
mod route;
mod webhook;

pub use channel::Telegram;
pub use config::{BotEntry, TelegramBotsConfig, TelegramConfig, env_prefix};
pub use events::{TelegramNotificationFailed, TelegramUpdateReceived};
pub use provider::TelegramServiceProvider;
pub use route::TelegramRoute;
pub use webhook::{TelegramWebhook, TelegramWebhookConfig};
