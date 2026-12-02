use std::fmt;

use ::laravel::config::Section;
use ::laravel::time::ExactDuration;

use crate::bot::BotConfig;
use crate::message::{ChatId, ParseMode};

/// The `telegram` configuration section, read from the environment (`config/telegram.php`).
///
/// Override single fields in `src/app.rs` with
/// `config.section_mut::<TelegramConfig>().logging = true`.
#[derive(Clone, Section)]
pub struct TelegramConfig {
    /// Bot token from @BotFather.
    #[env("TELEGRAM_BOT_TOKEN")]
    pub token: String,
    /// Default recipient: a chat id, or `@channelname`.
    #[env("TELEGRAM_CHAT_ID")]
    pub chat_id: Option<String>,
    /// Parse mode for messages that do not set one: `HTML`, `Markdown` or `MarkdownV2`.
    #[env("TELEGRAM_PARSE_MODE", default = ParseMode::Html)]
    pub parse_mode: ParseMode,
    /// Disable link previews by default.
    #[env("TELEGRAM_DISABLE_PREVIEW", default = false)]
    pub disable_web_page_preview: bool,
    /// Send silently by default.
    #[env("TELEGRAM_DISABLE_NOTIFICATION", default = false)]
    pub disable_notification: bool,
    /// API base URL without the token, for proxies, mirrors and tests.
    #[env("TELEGRAM_API_URL", default = "https://api.telegram.org/bot")]
    pub api_url: String,
    /// Request timeout.
    #[env("TELEGRAM_TIMEOUT", seconds, default = 30)]
    pub timeout: ExactDuration,
    /// Connect timeout.
    #[env("TELEGRAM_CONNECT_TIMEOUT", seconds, default = 10)]
    pub connect_timeout: ExactDuration,
    /// How many times to retry on HTTP 429.
    #[env("TELEGRAM_RETRY_TIMES", default = 3)]
    pub retry_times: u32,
    /// Milliseconds to wait between retries when Telegram sends no `retry_after`.
    #[env("TELEGRAM_RETRY_SLEEP_MS", default = 1000)]
    pub retry_sleep_ms: u64,
    /// Optional proxy URL.
    #[env("TELEGRAM_PROXY")]
    pub proxy: Option<String>,
    /// Emit a debug log line for every sent message.
    #[env("TELEGRAM_LOGGING", default = false)]
    pub logging: bool,
}

impl fmt::Debug for TelegramConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramConfig")
            .field("token", &if self.token.is_empty() { "<unset>" } else { "<redacted>" })
            .field("chat_id", &self.chat_id)
            .field("parse_mode", &self.parse_mode)
            .field("api_url", &self.api_url)
            .finish_non_exhaustive()
    }
}

impl TelegramConfig {
    /// The framework-independent client settings for this section.
    #[must_use]
    pub fn bot_config(&self) -> BotConfig {
        BotConfig {
            token: self.token.clone(),
            chat_id: self
                .chat_id
                .as_deref()
                .map(ChatId::parse)
                .filter(|chat_id| !chat_id.is_empty()),
            parse_mode: Some(self.parse_mode),
            disable_web_page_preview: self.disable_web_page_preview,
            disable_notification: self.disable_notification,
            api_url: self.api_url.clone(),
            timeout: self.timeout.into(),
            connect_timeout: self.connect_timeout.into(),
            retry_times: self.retry_times,
            retry_sleep: std::time::Duration::from_millis(self.retry_sleep_ms),
            proxy: self.proxy.clone().filter(|proxy| !proxy.is_empty()),
            logging: self.logging,
        }
    }
}
