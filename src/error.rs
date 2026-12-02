//! Typed errors, mirroring the PHP package's `TelegramApiException` and `TelegramChannelException`.

use crate::messages;

/// Result type used across the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong while talking to Telegram.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Telegram answered with `ok: false` or a non-2xx status.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// The channel or client is not configured correctly.
    #[error(transparent)]
    Channel(#[from] ChannelError),
    /// The request never produced a Telegram answer (connection, timeout, TLS, invalid body).
    ///
    /// The request URL is stripped from the error because it contains the bot token.
    #[error("Telegram request failed: {0}")]
    Http(#[source] reqwest::Error),
    /// The HTTP client could not be built, for example because of an invalid proxy URL.
    #[error("Invalid Telegram client configuration: {0}")]
    Config(String),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error.without_url())
    }
}

impl Error {
    /// The Telegram error code when this is an [`ApiError`].
    #[must_use]
    pub fn telegram_error_code(&self) -> Option<i64> {
        match self {
            Self::Api(error) => Some(error.code()),
            _ => None,
        }
    }
}

/// An error answered by the Telegram Bot API (`TelegramApiException`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Telegram API Error [{code}]: {description}")]
pub struct ApiError {
    code: i64,
    description: String,
    retry_after: Option<u64>,
}

impl ApiError {
    /// Create an API error from a Telegram error code and description.
    #[must_use]
    pub fn new(description: impl Into<String>, code: i64) -> Self {
        Self {
            code,
            description: description.into(),
            retry_after: None,
        }
    }

    /// Attach the `parameters.retry_after` value Telegram sent with a rate limit.
    #[must_use]
    pub fn with_retry_after(mut self, seconds: u64) -> Self {
        self.retry_after = Some(seconds);
        self
    }

    /// The Telegram `error_code` (or the HTTP status when Telegram sent none).
    #[must_use]
    pub fn code(&self) -> i64 {
        self.code
    }

    /// The Telegram `description`.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Seconds Telegram asked us to wait, when it said so.
    #[must_use]
    pub fn retry_after(&self) -> Option<u64> {
        self.retry_after
    }

    /// HTTP 429: too many requests.
    #[must_use]
    pub fn is_rate_limit(&self) -> bool {
        self.code == 429
    }

    /// HTTP 403: the bot was blocked by the user or lacks rights in the chat.
    #[must_use]
    pub fn is_bot_blocked(&self) -> bool {
        self.code == 403
    }

    /// HTTP 400: Telegram rejected the request.
    #[must_use]
    pub fn is_bad_request(&self) -> bool {
        self.code == 400
    }
}

/// A configuration or routing error raised before Telegram is called (`TelegramChannelException`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChannelError {
    /// The notifiable type cannot receive Telegram notifications.
    #[error("Notifiable [{0}] does not implement Receives<Telegram>.")]
    InvalidNotifiable(String),
    /// No chat id: not on the message, not from the notifiable, not in the configuration.
    #[error("{}", messages::MISSING_CHAT_ID)]
    MissingChatId,
    /// No bot token is configured.
    #[error("{}", messages::MISSING_TOKEN)]
    MissingToken,
}

impl ChannelError {
    /// Factory kept for parity with `TelegramChannelException::invalidNotifiable()`.
    #[must_use]
    pub fn invalid_notifiable(type_name: impl Into<String>) -> Self {
        Self::InvalidNotifiable(type_name.into())
    }

    /// Factory kept for parity with `TelegramChannelException::missingChatId()`.
    #[must_use]
    pub fn missing_chat_id() -> Self {
        Self::MissingChatId
    }

    /// Factory kept for parity with `TelegramChannelException::missingToken()`.
    #[must_use]
    pub fn missing_token() -> Self {
        Self::MissingToken
    }
}
