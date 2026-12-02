//! The Telegram Bot API client (`TelegramBot`).

use std::fmt;
use std::sync::Once;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::{ApiError, ChannelError, Error, Result};
use crate::message::{ChatId, ParseMode, TelegramMessage};
use crate::messages;
use crate::webhook::{CallbackAnswer, WebhookConfig, WebhookError, WebhookInfo};

/// The public Telegram Bot API base URL (without the token).
pub const DEFAULT_API_URL: &str = "https://api.telegram.org/bot";

const PUBLIC_SERVER: &str = "https://api.telegram.org";
const REDACTED: &str = "[REDACTED]";

/// Settings of a [`TelegramBot`]; the equivalent of `config/telegram.php`.
#[derive(Clone)]
pub struct BotConfig {
    /// Bot token from @BotFather (`TELEGRAM_BOT_TOKEN`).
    pub token: String,
    /// Default recipient used by the channel and `telegram:test` (`TELEGRAM_CHAT_ID`).
    pub chat_id: Option<ChatId>,
    /// Parse mode applied to messages that do not set one (`TELEGRAM_PARSE_MODE`).
    pub parse_mode: Option<ParseMode>,
    /// Disable link previews unless a message says otherwise (`TELEGRAM_DISABLE_PREVIEW`).
    pub disable_web_page_preview: bool,
    /// Send silently unless a message says otherwise (`TELEGRAM_DISABLE_NOTIFICATION`).
    pub disable_notification: bool,
    /// API base URL without the token, overridable for proxies, mirrors and tests (`TELEGRAM_API_URL`).
    pub api_url: String,
    /// Total request timeout (`TELEGRAM_TIMEOUT`).
    pub timeout: Duration,
    /// Connect timeout (`TELEGRAM_CONNECT_TIMEOUT`).
    pub connect_timeout: Duration,
    /// How many times to retry on HTTP 429 (`TELEGRAM_RETRY_TIMES`).
    pub retry_times: u32,
    /// Wait between retries when Telegram sends no `retry_after` (`TELEGRAM_RETRY_SLEEP_MS`).
    pub retry_sleep: Duration,
    /// Optional proxy URL (`TELEGRAM_PROXY`).
    pub proxy: Option<String>,
    /// Emit a `tracing` debug event for every sent message (`TELEGRAM_LOGGING`).
    pub logging: bool,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            token: String::new(),
            chat_id: None,
            parse_mode: Some(ParseMode::Html),
            disable_web_page_preview: false,
            disable_notification: false,
            api_url: DEFAULT_API_URL.to_owned(),
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            retry_times: 3,
            retry_sleep: Duration::from_millis(1000),
            proxy: None,
            logging: false,
        }
    }
}

impl fmt::Debug for BotConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = if self.token.is_empty() { "<unset>" } else { "<redacted>" };

        f.debug_struct("BotConfig")
            .field("token", &token)
            .field("chat_id", &self.chat_id)
            .field("parse_mode", &self.parse_mode)
            .field("disable_web_page_preview", &self.disable_web_page_preview)
            .field("disable_notification", &self.disable_notification)
            .field("api_url", &self.api_url)
            .field("timeout", &self.timeout)
            .field("connect_timeout", &self.connect_timeout)
            .field("retry_times", &self.retry_times)
            .field("retry_sleep", &self.retry_sleep)
            .field("proxy", &self.proxy.as_ref().map(|_| "<redacted>"))
            .field("logging", &self.logging)
            .finish()
    }
}

impl BotConfig {
    /// A configuration with the given token and the PHP package's defaults.
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            ..Self::default()
        }
    }

    /// Set the default recipient chat.
    #[must_use]
    pub fn chat_id(mut self, chat_id: impl Into<ChatId>) -> Self {
        self.chat_id = Some(chat_id.into());
        self
    }

    /// Set the default parse mode (`None` sends messages without one).
    #[must_use]
    pub fn parse_mode(mut self, mode: Option<ParseMode>) -> Self {
        self.parse_mode = mode;
        self
    }

    /// Set the API base URL, without the token.
    #[must_use]
    pub fn api_url(mut self, url: impl Into<String>) -> Self {
        self.api_url = url.into();
        self
    }

    /// Set the retry policy for HTTP 429 answers.
    #[must_use]
    pub fn retry(mut self, times: u32, sleep: Duration) -> Self {
        self.retry_times = times;
        self.retry_sleep = sleep;
        self
    }

    /// Set the total and connect timeouts.
    #[must_use]
    pub fn timeouts(mut self, timeout: Duration, connect_timeout: Duration) -> Self {
        self.timeout = timeout;
        self.connect_timeout = connect_timeout;
        self
    }

    /// Route requests through a proxy.
    #[must_use]
    pub fn proxy(mut self, url: impl Into<String>) -> Self {
        self.proxy = Some(url.into());
        self
    }

    /// Turn the debug event on or off.
    #[must_use]
    pub fn logging(mut self, enabled: bool) -> Self {
        self.logging = enabled;
        self
    }
}

/// Basic information about the bot, from `getMe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotInfo {
    /// The bot's user id.
    pub id: i64,
    /// Always `true` for a bot.
    #[serde(default)]
    pub is_bot: bool,
    /// The bot's display name.
    #[serde(default)]
    pub first_name: String,
    /// The bot's `@username`, without the `@`.
    #[serde(default)]
    pub username: Option<String>,
    /// Every other field Telegram returned.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An async client for the Telegram Bot API.
///
/// Cloning is cheap and shares the connection pool.
#[derive(Clone)]
pub struct TelegramBot {
    config: BotConfig,
    client: reqwest::Client,
}

impl fmt::Debug for TelegramBot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramBot")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl TelegramBot {
    /// Build a client from the given settings.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when the HTTP client cannot be built, for example because the
    /// proxy URL is invalid.
    pub fn new(mut config: BotConfig) -> Result<Self> {
        install_tls_provider();

        config.api_url = config.api_url.trim_end_matches('/').to_owned();

        let mut builder = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout);

        if let Some(proxy) = config.proxy.as_deref().filter(|proxy| !proxy.is_empty()) {
            let proxy = reqwest::Proxy::all(proxy).map_err(|error| Error::Config(error.without_url().to_string()))?;
            builder = builder.proxy(proxy);
        }

        let client = builder
            .build()
            .map_err(|error| Error::Config(error.without_url().to_string()))?;

        Ok(Self { config, client })
    }

    /// The settings this client was built with.
    #[must_use]
    pub fn config(&self) -> &BotConfig {
        &self.config
    }

    /// Send a text message to the given chat.
    ///
    /// Accepts a plain `&str`/`String` or a [`TelegramMessage`]. Configured defaults (parse mode,
    /// link previews, silent delivery) apply to anything the message did not set itself.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingToken`] without a token, [`Error::Api`] when Telegram refuses the
    /// message, [`Error::Http`] when it cannot be reached.
    pub async fn send_message(&self, chat_id: impl Into<ChatId>, message: impl Into<TelegramMessage>) -> Result<Value> {
        self.ensure_token()?;

        let chat_id = chat_id.into();
        let message = message.into();
        let mut payload = message.payload();

        payload["chat_id"] = json!(chat_id);

        if payload.get("parse_mode").is_none()
            && let Some(mode) = self.config.parse_mode
        {
            payload["parse_mode"] = json!(mode);
        }

        if payload.get("disable_web_page_preview").is_none() && self.config.disable_web_page_preview {
            payload["disable_web_page_preview"] = json!(true);
        }

        if payload.get("disable_notification").is_none() && self.config.disable_notification {
            payload["disable_notification"] = json!(true);
        }

        if self.config.logging {
            tracing::debug!(
                chat_id = %chat_id,
                text = message.get_text().unwrap_or_default(),
                "[LaravelTelegram] Sending message"
            );
        }

        self.request("sendMessage", payload).await
    }

    /// Resolve the recipient and send, the way the notification channel does.
    ///
    /// The chat is the message's own [`to`](TelegramMessage::to) override, else `route` (when not
    /// empty), else the configured default chat.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingChatId`] when no chat can be resolved, otherwise see
    /// [`send_message`](Self::send_message).
    pub async fn deliver(&self, route: Option<&str>, message: TelegramMessage) -> Result<Value> {
        let chat_id = self.resolve_chat_id(route, &message)?;

        self.send_message(chat_id, message).await
    }

    /// Message override, then `route`, then the configured default chat.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingChatId`] when none of them is set.
    pub fn resolve_chat_id(&self, route: Option<&str>, message: &TelegramMessage) -> Result<ChatId> {
        message
            .get_chat_id()
            .filter(|chat_id| !chat_id.is_empty())
            .cloned()
            .or_else(|| route.map(ChatId::parse).filter(|chat_id| !chat_id.is_empty()))
            .or_else(|| self.config.chat_id.clone().filter(|chat_id| !chat_id.is_empty()))
            .ok_or_else(|| ChannelError::MissingChatId.into())
    }

    /// Send a photo by URL or `file_id`.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_photo(&self, chat_id: impl Into<ChatId>, photo: impl Into<String>) -> Result<Value> {
        self.send_photo_with(chat_id, photo, Map::new()).await
    }

    /// Send a photo with extra parameters such as `caption` or `parse_mode`.
    ///
    /// Entries in `extras` override the base parameters, like `array_merge` in the PHP package.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_photo_with(
        &self,
        chat_id: impl Into<ChatId>,
        photo: impl Into<String>,
        extras: Map<String, Value>,
    ) -> Result<Value> {
        self.send_media("sendPhoto", "photo", chat_id.into(), photo.into(), extras)
            .await
    }

    /// Send a document by URL or `file_id`.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_document(&self, chat_id: impl Into<ChatId>, document: impl Into<String>) -> Result<Value> {
        self.send_document_with(chat_id, document, Map::new()).await
    }

    /// Send a document with extra parameters such as `caption`.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_document_with(
        &self,
        chat_id: impl Into<ChatId>,
        document: impl Into<String>,
        extras: Map<String, Value>,
    ) -> Result<Value> {
        self.send_media("sendDocument", "document", chat_id.into(), document.into(), extras)
            .await
    }

    /// Get basic information about the bot (`getMe`).
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message); also [`Error::Http`] when the result is not a
    /// bot user object.
    pub async fn get_me(&self) -> Result<BotInfo> {
        let result = self.request("getMe", json!({})).await?;

        serde_json::from_value(result)
            .map_err(|error| Error::Api(ApiError::new(format!("Unexpected getMe result: {error}"), 0)))
    }

    /// Tell Telegram to post updates to `webhook.url` (`setWebhook`).
    ///
    /// The configuration is checked first; a missing URL or a secret token Telegram would refuse
    /// is answered locally as a `400` [`ApiError`], without a request.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn set_webhook(&self, webhook: &WebhookConfig) -> Result<()> {
        webhook.validate().map_err(local_bad_request)?;

        let params = serde_json::to_value(webhook).map_err(|error| ApiError::new(error.to_string(), 0))?;

        self.request("setWebhook", params).await.map(drop)
    }

    /// Remove the webhook (`deleteWebhook`), for example to go back to long polling.
    /// `drop_pending_updates` also discards the updates not delivered yet.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn delete_webhook(&self, drop_pending_updates: bool) -> Result<()> {
        self.request("deleteWebhook", json!({ "drop_pending_updates": drop_pending_updates }))
            .await
            .map(drop)
    }

    /// The current webhook status (`getWebhookInfo`).
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message); also an [`ApiError`] with code `0` when the
    /// result is not a webhook info object.
    pub async fn get_webhook_info(&self) -> Result<WebhookInfo> {
        let result = self.request("getWebhookInfo", json!({})).await?;

        serde_json::from_value(result).map_err(|error| {
            Error::Api(ApiError::new(
                self.redact(&format!("Unexpected getWebhookInfo result: {error}")),
                0,
            ))
        })
    }

    /// Answer the press of an inline callback button (`answerCallbackQuery`). Telegram shows a
    /// spinner on the button until it is answered.
    ///
    /// An empty callback query id is answered locally as a `400` [`ApiError`], without a request.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn answer_callback_query(&self, answer: &CallbackAnswer) -> Result<()> {
        if answer.callback_query_id.trim().is_empty() {
            return Err(local_bad_request(WebhookError::MissingCallbackId));
        }

        let params = serde_json::to_value(answer).map_err(|error| ApiError::new(error.to_string(), 0))?;

        self.request("answerCallbackQuery", params).await.map(drop)
    }

    /// Call any Telegram Bot API method with a JSON body (`request`).
    ///
    /// Returns the `result` field of the answer (or the whole body when there is none). HTTP 429
    /// answers are retried up to `retry_times`, waiting `retry_after` seconds when Telegram sends
    /// it, otherwise `retry_sleep`.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        self.ensure_token()?;

        let url = self.endpoint(method);

        for attempt in 0..=self.config.retry_times {
            let response = self.client.post(&url).json(&params).send().await?;
            let status = response.status();
            let bytes = response.bytes().await?;
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

            if status.is_success() && body.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                return Ok(body.get("result").cloned().unwrap_or(body));
            }

            let code = body
                .get("error_code")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| i64::from(status.as_u16()));
            let description = self.redact(
                body.get("description")
                    .and_then(Value::as_str)
                    .unwrap_or(messages::UNKNOWN_API_ERROR),
            );
            let retry_after = body.pointer("/parameters/retry_after").and_then(Value::as_u64);

            if code == 429 && attempt < self.config.retry_times {
                let wait = retry_after.map_or(self.config.retry_sleep, Duration::from_secs);

                tracing::debug!(
                    attempt,
                    wait_ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX),
                    "[LaravelTelegram] Rate limited, retrying"
                );

                tokio::time::sleep(wait).await;

                continue;
            }

            let mut error = ApiError::new(description, code);

            if let Some(seconds) = retry_after {
                error = error.with_retry_after(seconds);
            }

            return Err(error.into());
        }

        Err(ApiError::new(messages::MAX_RETRIES, 429).into())
    }

    async fn send_media(
        &self,
        method: &str,
        field: &str,
        chat_id: ChatId,
        media: String,
        extras: Map<String, Value>,
    ) -> Result<Value> {
        let mut params = Map::new();

        params.insert("chat_id".into(), json!(chat_id));
        params.insert(field.into(), Value::String(media));
        params.extend(extras);

        self.request(method, Value::Object(params)).await
    }

    /// The full request URL for a method: `<server>/bot<TOKEN>/<method>`.
    ///
    /// `api_url` may be the server root, the root with a trailing slash, the legacy `.../bot` form
    /// or a custom Bot API server; an empty value means the public Telegram server. The result
    /// contains the bot token, so never log it.
    #[must_use]
    pub fn endpoint(&self, method: &str) -> String {
        let base = self.config.api_url.trim().trim_end_matches('/');
        let base = base.strip_suffix("/bot").unwrap_or(base).trim_end_matches('/');
        let base = if base.is_empty() { PUBLIC_SERVER } else { base };

        format!("{base}/bot{}/{method}", self.config.token)
    }

    /// Remove the bot token, raw or percent-encoded, from text that may end up in an error.
    fn redact(&self, text: &str) -> String {
        let token = &self.config.token;

        if token.is_empty() {
            return text.to_owned();
        }

        text.replace(token.as_str(), REDACTED)
            .replace(&percent_encode(token), REDACTED)
    }

    fn ensure_token(&self) -> Result<()> {
        if self.config.token.is_empty() {
            return Err(ChannelError::MissingToken.into());
        }

        Ok(())
    }
}

/// A request refused before calling Telegram, reported the way Telegram reports a bad request.
fn local_bad_request(error: WebhookError) -> Error {
    ApiError::new(error.to_string(), 400).into()
}

fn install_tls_provider() {
    static INSTALL: Once = Once::new();

    // reqwest is built without a crypto provider and panics building any client without one...
    INSTALL.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
    });
}

/// Percent-encode everything except RFC 3986 unreserved characters, like PHP's `rawurlencode`.
fn percent_encode(text: &str) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::with_capacity(text.len());

    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }

    encoded
}
