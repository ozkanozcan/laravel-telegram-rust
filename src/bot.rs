//! The Telegram Bot API client (`TelegramBot`).

use std::fmt;
use std::sync::Once;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::api_response::ApiResponse;
use crate::content::{Prepared, TelegramContent};
use crate::error::{ApiError, ChannelError, Error, Result};
use crate::media::InputFile;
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
        self.send_to(chat_id, TelegramContent::Message(message.into())).await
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
        self.deliver_content(route, TelegramContent::Message(message)).await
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

        self.execute(method, &Body::Json(&params)).await
    }

    /// Call any Bot API method with a JSON body and get the whole Telegram answer, not only its
    /// `result` (`request`, but with the envelope).
    ///
    /// Use it when `ok`, `description`, `error_code` or `parameters` matter, for example to show
    /// what `setWebhook` answered. [`request`](Self::request) is unchanged.
    ///
    /// Telegram's refusals are data here: an answer with `ok: false` is `Ok`, so check
    /// [`ApiResponse::ok`] or turn it into an error with [`ApiResponse::into_result`]. The rate
    /// limit policy is the same as `request`: HTTP 429 answers are retried up to `retry_times`, and
    /// when the retries run out the last answer (`ok: false`, `error_code` 429) is returned.
    ///
    /// # Errors
    ///
    /// A missing token ([`ChannelError::MissingToken`]), a transport failure ([`Error::Http`]), or
    /// an HTTP answer that is not a Bot API envelope (no JSON object with a boolean `ok`, for
    /// example an error page from a proxy), which is an [`ApiError`] carrying the HTTP status.
    pub async fn request_raw(&self, method: &str, params: Value) -> Result<ApiResponse> {
        self.ensure_token()?;

        let reply = self.exchange(method, &Body::Json(&params)).await?;

        let Some(mut response) = ApiResponse::from_body(&reply.body, reply.status) else {
            return Err(ApiError::new(messages::UNKNOWN_API_ERROR, reply.code).into());
        };

        response.description = response.description.map(|text| self.redact(&text));

        Ok(response)
    }

    /// Call any Bot API method with file uploads, as `multipart/form-data`.
    ///
    /// Each upload is a `(field, file)` pair; refer to a field from JSON parameters with
    /// `attach://<field>`. String parameters are sent as they are, other JSON values encoded.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message); also a `400` [`ApiError`] when a file cannot be
    /// read or is not an upload.
    pub async fn request_with_files<I, S>(&self, method: &str, params: Map<String, Value>, files: I) -> Result<Value>
    where
        I: IntoIterator<Item = (S, InputFile)>,
        S: Into<String>,
    {
        self.ensure_token()?;

        let mut parts = Vec::new();

        for (name, file) in files {
            let (data, filename) = file.read().await?;
            parts.push((name.into(), data, filename));
        }

        if parts.is_empty() {
            return self.execute(method, &Body::Json(&Value::Object(params))).await;
        }

        self.execute(
            method,
            &Body::Multipart {
                params: &params,
                files: &parts,
            },
        )
        .await
    }

    async fn execute(&self, method: &str, body: &Body<'_>) -> Result<Value> {
        let reply = self.exchange(method, body).await?;

        if reply.success {
            return Ok(reply.body.get("result").cloned().unwrap_or(reply.body));
        }

        let description = self.redact(
            reply
                .body
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or(messages::UNKNOWN_API_ERROR),
        );
        let mut error = ApiError::new(description, reply.code);

        if let Some(seconds) = reply.retry_after {
            error = error.with_retry_after(seconds);
        }

        Err(error.into())
    }

    /// One call with the 429 retry policy; the last answer is returned whatever it says.
    async fn exchange(&self, method: &str, body: &Body<'_>) -> Result<Reply> {
        let url = self.endpoint(method);

        for attempt in 0..=self.config.retry_times {
            let request = match body {
                Body::Json(params) => self.client.post(&url).json(params),
                Body::Multipart { params, files } => self.client.post(&url).multipart(multipart(params, files)),
            };

            let response = request.send().await?;
            let status = response.status();
            let bytes = response.bytes().await?;
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

            let success = status.is_success() && body.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let code = body
                .get("error_code")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| i64::from(status.as_u16()));
            let retry_after = body.pointer("/parameters/retry_after").and_then(Value::as_u64);

            if !success && code == 429 && attempt < self.config.retry_times {
                let wait = retry_after.map_or(self.config.retry_sleep, Duration::from_secs);

                tracing::debug!(
                    attempt,
                    wait_ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX),
                    "[LaravelTelegram] Rate limited, retrying"
                );

                tokio::time::sleep(wait).await;

                continue;
            }

            return Ok(Reply {
                status: status.as_u16(),
                body,
                success,
                code,
                retry_after,
            });
        }

        Err(ApiError::new(messages::MAX_RETRIES, 429).into())
    }

    /// Send any message type to a chat: a [`TelegramMessage`], [`TelegramFile`](crate::TelegramFile),
    /// [`TelegramPoll`](crate::TelegramPoll), ... Configured defaults apply to what the message did
    /// not set: the parse mode to text and captions, link previews to text, silent delivery to
    /// every kind but drafts. A message with [`chunk`](TelegramMessage::chunk) is sent in parts and
    /// the results come back as an array. Local files are uploaded as `multipart/form-data`.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message); also a `400` [`ApiError`] for content refused
    /// before sending (no file, an invalid file identifier, an unreadable file, a draft without
    /// its identifier).
    pub async fn send_to(&self, chat_id: impl Into<ChatId>, content: impl Into<TelegramContent>) -> Result<Value> {
        self.ensure_token()?;

        let chat_id = chat_id.into();
        let content = content.into();

        if let TelegramContent::Message(message) = &content
            && message.should_chunk()
        {
            return self.send_chunked(&chat_id, &content, message).await;
        }

        let prepared = content.prepare(&self.config)?;

        self.dispatch(&chat_id, prepared).await
    }

    /// Send a message to its own [`to`](TelegramMessage::to) chat, else the configured default
    /// chat.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingChatId`] without a chat, otherwise see [`send_to`](Self::send_to).
    pub async fn send(&self, content: impl Into<TelegramContent>) -> Result<Value> {
        let content = content.into();
        let chat_id = self.resolve_chat(None, &content)?;

        self.send_to(chat_id, content).await
    }

    /// Resolve the recipient and send any message type, the way the notification channel does.
    /// A message whose [`send_when`](TelegramMessage::send_when) condition is false is skipped and
    /// `Value::Null` returned.
    ///
    /// # Errors
    ///
    /// See [`resolve_chat`](Self::resolve_chat) and [`send_to`](Self::send_to).
    pub async fn deliver_content(&self, route: Option<&str>, content: TelegramContent) -> Result<Value> {
        if !content.can_send() {
            return Ok(Value::Null);
        }

        let chat_id = self.resolve_chat(route, &content)?;

        self.send_to(chat_id, content).await
    }

    /// The chat of any message type: its own override, then `route` (when not empty), then the
    /// configured default chat.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingChatId`] when none of them is set.
    pub fn resolve_chat(&self, route: Option<&str>, content: &TelegramContent) -> Result<ChatId> {
        content
            .get_chat_id()
            .filter(|chat_id| !chat_id.is_empty())
            .cloned()
            .or_else(|| route.map(ChatId::parse).filter(|chat_id| !chat_id.is_empty()))
            .or_else(|| self.config.chat_id.clone().filter(|chat_id| !chat_id.is_empty()))
            .ok_or_else(|| ChannelError::MissingChatId.into())
    }

    /// A client with the same settings and another token, for a message's `token` override.
    ///
    /// # Errors
    ///
    /// See [`new`](Self::new).
    pub fn with_token(&self, token: impl Into<String>) -> Result<Self> {
        let mut config = self.config.clone();
        config.token = token.into();

        Self::new(config)
    }

    /// Turn a rich message draft into a permanent message with `sendRichMessage` (`finalize`).
    ///
    /// # Errors
    ///
    /// See [`send_to`](Self::send_to).
    pub async fn finalize_draft(
        &self,
        chat_id: impl Into<ChatId>,
        draft: &crate::TelegramRichMessageDraft,
    ) -> Result<Value> {
        self.send_to(chat_id, draft.message().clone()).await
    }

    async fn send_chunked(
        &self,
        chat_id: &ChatId,
        content: &TelegramContent,
        message: &TelegramMessage,
    ) -> Result<Value> {
        let Prepared { method, mut params, .. } = content.prepare(&self.config)?;
        let markup = params.remove("reply_markup");
        let chunks = message.text_chunks();
        let last = chunks.len().saturating_sub(1);
        let mut results = Vec::with_capacity(chunks.len());

        for (index, chunk) in chunks.into_iter().enumerate() {
            let mut params = params.clone();
            params.insert("text".into(), Value::String(chunk));

            if index == last
                && let Some(markup) = &markup
            {
                params.insert("reply_markup".into(), markup.clone());
            }

            let prepared = Prepared {
                method,
                params,
                uploads: Vec::new(),
            };

            results.push(self.dispatch(chat_id, prepared).await?);

            if index != last {
                // Telegram rate limiting safety between chunks, as in the PHP package.
                tokio::time::sleep(CHUNK_PAUSE).await;
            }
        }

        Ok(Value::Array(results))
    }

    async fn dispatch(&self, chat_id: &ChatId, prepared: Prepared) -> Result<Value> {
        let Prepared {
            method,
            mut params,
            uploads,
        } = prepared;

        params.insert("chat_id".into(), json!(chat_id));

        if self.config.logging {
            let text = params.get("text").and_then(Value::as_str).unwrap_or_default();

            tracing::debug!(
                chat_id = %chat_id,
                method,
                text,
                "[LaravelTelegram] Sending message"
            );
        }

        if uploads.is_empty() {
            return self.request(method, Value::Object(params)).await;
        }

        let files = uploads.into_iter().map(|upload| (upload.name, upload.file));

        self.request_with_files(method, params, files).await
    }

    /// Show a chat action such as `typing` or `upload_photo` (`sendChatAction`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn send_chat_action(&self, chat_id: impl Into<ChatId>, action: &str) -> Result<Value> {
        self.request("sendChatAction", json!({ "chat_id": chat_id.into(), "action": action }))
            .await
    }

    /// Edit the text of a message (`editMessageText`), with `chat_id` and `message_id` or
    /// `inline_message_id` in `params`.
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn edit_message_text(&self, params: Value) -> Result<Value> {
        self.request("editMessageText", params).await
    }

    /// Edit the caption of a message (`editMessageCaption`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn edit_message_caption(&self, params: Value) -> Result<Value> {
        self.request("editMessageCaption", params).await
    }

    /// Replace the media of a message (`editMessageMedia`). Upload a new file with
    /// [`request_with_files`](Self::request_with_files) and `attach://` instead.
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn edit_message_media(&self, params: Value) -> Result<Value> {
        self.request("editMessageMedia", params).await
    }

    /// Replace the inline keyboard of a message (`editMessageReplyMarkup`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn edit_message_reply_markup(&self, params: Value) -> Result<Value> {
        self.request("editMessageReplyMarkup", params).await
    }

    /// Stop a poll (`stopPoll`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn stop_poll(&self, chat_id: impl Into<ChatId>, message_id: i64) -> Result<Value> {
        self.request(
            "stopPoll",
            json!({ "chat_id": chat_id.into(), "message_id": message_id }),
        )
        .await
    }

    /// Delete a message (`deleteMessage`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn delete_message(&self, chat_id: impl Into<ChatId>, message_id: i64) -> Result<Value> {
        self.request(
            "deleteMessage",
            json!({ "chat_id": chat_id.into(), "message_id": message_id }),
        )
        .await
    }

    /// Delete several messages of one chat (`deleteMessages`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn delete_messages(&self, chat_id: impl Into<ChatId>, message_ids: &[i64]) -> Result<Value> {
        self.request(
            "deleteMessages",
            json!({ "chat_id": chat_id.into(), "message_ids": message_ids }),
        )
        .await
    }

    /// Forward a message (`forwardMessage`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn forward_message(
        &self,
        chat_id: impl Into<ChatId>,
        from_chat_id: impl Into<ChatId>,
        message_id: i64,
    ) -> Result<Value> {
        self.request(
            "forwardMessage",
            json!({ "chat_id": chat_id.into(), "from_chat_id": from_chat_id.into(), "message_id": message_id }),
        )
        .await
    }

    /// Copy a message without a link to the original (`copyMessage`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn copy_message(
        &self,
        chat_id: impl Into<ChatId>,
        from_chat_id: impl Into<ChatId>,
        message_id: i64,
    ) -> Result<Value> {
        self.request(
            "copyMessage",
            json!({ "chat_id": chat_id.into(), "from_chat_id": from_chat_id.into(), "message_id": message_id }),
        )
        .await
    }

    /// Information about a chat (`getChat`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn get_chat(&self, chat_id: impl Into<ChatId>) -> Result<Value> {
        self.request("getChat", json!({ "chat_id": chat_id.into() })).await
    }

    /// A member of a chat (`getChatMember`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn get_chat_member(&self, chat_id: impl Into<ChatId>, user_id: i64) -> Result<Value> {
        self.request(
            "getChatMember",
            json!({ "chat_id": chat_id.into(), "user_id": user_id }),
        )
        .await
    }

    /// Set the command list users see in the menu (`setMyCommands`), for example
    /// [`CommandBus::bot_commands`](crate::commands::CommandBus::bot_commands).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn set_my_commands(&self, commands: Vec<Value>) -> Result<Value> {
        self.request("setMyCommands", json!({ "commands": commands })).await
    }

    /// The command list users see (`getMyCommands`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn get_my_commands(&self) -> Result<Value> {
        self.request("getMyCommands", json!({})).await
    }

    /// Remove the command list (`deleteMyCommands`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request).
    pub async fn delete_my_commands(&self) -> Result<Value> {
        self.request("deleteMyCommands", json!({})).await
    }

    /// Information about a file and its download path (`getFile`).
    ///
    /// # Errors
    ///
    /// See [`request`](Self::request); also an [`ApiError`] with code `0` for an unexpected result.
    pub async fn get_file(&self, file_id: &str) -> Result<FileInfo> {
        let result = self.request("getFile", json!({ "file_id": file_id })).await?;

        serde_json::from_value(result)
            .map_err(|error| ApiError::new(format!("Unexpected getFile result: {error}"), 0).into())
    }

    /// Download a file by its `file_id` (`downloadFile`, returning the bytes instead of writing
    /// them to disk).
    ///
    /// # Errors
    ///
    /// See [`get_file`](Self::get_file); an [`ApiError`] with the HTTP status when the download
    /// fails.
    pub async fn download_file(&self, file_id: &str) -> Result<Vec<u8>> {
        let file = self.get_file(file_id).await?;
        let path = file
            .file_path
            .ok_or_else(|| ApiError::new("Telegram returned no file_path for the file.", 0))?;

        let url = format!("{}/file/bot{}/{path}", self.server(), self.config.token);
        let response = self.client.get(&url).send().await?;
        let status = response.status();

        if !status.is_success() {
            return Err(ApiError::new(
                format!("Could not download the file ({status})."),
                i64::from(status.as_u16()),
            )
            .into());
        }

        Ok(response.bytes().await?.to_vec())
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
        format!("{}/bot{}/{method}", self.server(), self.config.token)
    }

    /// The Bot API server root, without `/bot` and the token.
    fn server(&self) -> &str {
        let base = self.config.api_url.trim().trim_end_matches('/');
        let base = base.strip_suffix("/bot").unwrap_or(base).trim_end_matches('/');

        if base.is_empty() { PUBLIC_SERVER } else { base }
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

/// The pause between the parts of a chunked message.
const CHUNK_PAUSE: Duration = Duration::from_secs(1);

/// A request body, rebuilt for every attempt.
/// One answer of Telegram, after the retries.
struct Reply {
    status: u16,
    body: Value,
    success: bool,
    code: i64,
    retry_after: Option<u64>,
}

enum Body<'a> {
    Json(&'a Value),
    Multipart {
        params: &'a Map<String, Value>,
        files: &'a [(String, Vec<u8>, String)],
    },
}

/// The `multipart/form-data` form: strings as they are, other values JSON-encoded, then files.
fn multipart(params: &Map<String, Value>, files: &[(String, Vec<u8>, String)]) -> reqwest::multipart::Form {
    let mut form = reqwest::multipart::Form::new();

    for (name, value) in params {
        let text = match value {
            Value::Null => continue,
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };

        form = form.text(name.clone(), text);
    }

    for (name, data, filename) in files {
        form = form.part(
            name.clone(),
            reqwest::multipart::Part::bytes(data.clone()).file_name(filename.clone()),
        );
    }

    form
}

/// A file ready to download, from `getFile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileInfo {
    /// The file's identifier.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Size in bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
    /// The path to download the file from, valid for at least an hour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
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
            // rustls deprecates the ring provider (no post-quantum key exchange), but the
            // alternative compiles aws-lc's C sources, which laravel-rust avoids too.
            #[allow(deprecated)]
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
