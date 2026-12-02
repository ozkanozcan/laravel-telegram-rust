//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local.
//! The core ([`crate::TelegramBot`], [`crate::TelegramMessage`]) never depends on it.

mod channel;
mod command;
mod config;
mod provider;
mod webhook;

pub use channel::Telegram;
pub use config::TelegramConfig;
pub use provider::TelegramServiceProvider;
pub use webhook::{TelegramWebhook, TelegramWebhookConfig};
