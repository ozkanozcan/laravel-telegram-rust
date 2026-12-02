//! Receiving updates from Telegram through a webhook.
//!
//! This module does not depend on any framework: [`Update`] parses an incoming update,
//! [`verify_secret_token`] checks the `X-Telegram-Bot-Api-Secret-Token` header and
//! [`WebhookVerifier`] runs every check a webhook endpoint needs (method, secret, body size, JSON)
//! and says which HTTP status to answer when one fails. The Laravel Rust handler built on it is
//! [`TelegramWebhook`](crate::integration::TelegramWebhook), behind the `laravel` feature.
//!
//! Register the webhook with [`TelegramBot::set_webhook`](crate::TelegramBot::set_webhook) and a
//! [`WebhookConfig`] that carries a secret token.

use serde::{Deserialize, Serialize};

/// The request header in which Telegram sends the secret token given to `setWebhook`.
pub const SECRET_TOKEN_HEADER: &str = "X-Telegram-Bot-Api-Secret-Token";

/// The largest update body accepted unless told otherwise (1 MiB; real updates are a few KiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 1 << 20;

/// Why a webhook request or a webhook setting was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WebhookError {
    /// No webhook secret token is configured. Verification refuses to run without one, because an
    /// unverified endpoint accepts forged updates from anyone who knows its URL.
    #[error("The webhook secret token is not configured, set TELEGRAM_WEBHOOK_SECRET in your .env file.")]
    MissingSecret,
    /// The secret token header is missing or does not match.
    #[error("Invalid webhook secret token.")]
    InvalidSecretToken,
    /// A secret token Telegram would refuse: it must be 1 to 256 characters of `A-Z`, `a-z`,
    /// `0-9`, `_` and `-`.
    #[error("The webhook secret token must be 1 to 256 characters of A-Z, a-z, 0-9, _ and -.")]
    InvalidSecret,
    /// `setWebhook` was called without a URL.
    #[error("The webhook needs an HTTPS URL.")]
    MissingUrl,
    /// `answerCallbackQuery` was called without a callback query id.
    #[error("The callback answer needs the callback query id.")]
    MissingCallbackId,
    /// The webhook request used another method than `POST`.
    #[error("Telegram webhooks are POST requests.")]
    MethodNotAllowed,
    /// The update body is over the size limit.
    #[error("The update body is too large.")]
    BodyTooLarge,
    /// The body is not a Telegram update: invalid JSON or no `update_id`.
    #[error("The body is not a valid update: {0}")]
    InvalidUpdate(String),
}

impl WebhookError {
    /// The HTTP status a webhook endpoint answers with for this error.
    ///
    /// `405` for a wrong method, `401` for a wrong secret token, `413` for an oversize body, `400`
    /// for a body that is not an update, and `500` when no secret is configured (a server
    /// mistake, so Telegram keeps the update and retries once it is fixed).
    #[must_use]
    pub fn status(&self) -> u16 {
        match self {
            Self::MethodNotAllowed => 405,
            Self::InvalidSecretToken => 401,
            Self::BodyTooLarge => 413,
            Self::InvalidUpdate(_) | Self::InvalidSecret | Self::MissingUrl | Self::MissingCallbackId => 400,
            Self::MissingSecret => 500,
        }
    }
}

/// The `setWebhook` request. Only [`url`](Self::url) is required.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookConfig {
    /// The HTTPS endpoint Telegram posts updates to.
    pub url: String,
    /// Sent back in the `X-Telegram-Bot-Api-Secret-Token` header of every update, so the endpoint
    /// can tell Telegram from anyone else. 1 to 256 characters of `A-Z`, `a-z`, `0-9`, `_` and
    /// `-`. Strongly recommended; the webhook handlers refuse to run without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_token: Option<String>,
    /// The update types to receive, for example `message` and `callback_query`. `None` keeps the
    /// current setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_updates: Option<Vec<String>>,
    /// The most simultaneous connections Telegram opens, 1 to 100. `None` means Telegram's
    /// default (40).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_connections: Option<u32>,
    /// Discard the updates queued so far.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drop_pending_updates: bool,
    /// A fixed IP address for Telegram to use instead of resolving the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip_address: Option<String>,
}

impl WebhookConfig {
    /// A webhook for the given URL.
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            ..Self::default()
        }
    }

    /// Set the secret token Telegram sends back with every update.
    #[must_use]
    pub fn secret_token(mut self, secret: impl Into<String>) -> Self {
        self.secret_token = Some(secret.into());
        self
    }

    /// Receive only these update types.
    #[must_use]
    pub fn allowed_updates<I, S>(mut self, kinds: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_updates = Some(kinds.into_iter().map(Into::into).collect());
        self
    }

    /// Limit the simultaneous connections Telegram opens (1 to 100).
    #[must_use]
    pub fn max_connections(mut self, connections: u32) -> Self {
        self.max_connections = Some(connections);
        self
    }

    /// Discard the updates queued so far.
    #[must_use]
    pub fn drop_pending_updates(mut self, drop: bool) -> Self {
        self.drop_pending_updates = drop;
        self
    }

    /// Have Telegram connect to this IP address instead of resolving the host.
    #[must_use]
    pub fn ip_address(mut self, ip: impl Into<String>) -> Self {
        self.ip_address = Some(ip.into());
        self
    }

    /// Check the URL and the secret token before calling Telegram.
    ///
    /// # Errors
    ///
    /// [`WebhookError::MissingUrl`] for an empty URL, [`WebhookError::InvalidSecret`] for a secret
    /// token Telegram would refuse.
    pub fn validate(&self) -> Result<(), WebhookError> {
        if self.url.trim().is_empty() {
            return Err(WebhookError::MissingUrl);
        }

        if let Some(secret) = &self.secret_token
            && !is_valid_secret(secret)
        {
            return Err(WebhookError::InvalidSecret);
        }

        Ok(())
    }
}

/// Whether Telegram accepts `secret` as a webhook secret token: 1 to 256 characters of `A-Z`,
/// `a-z`, `0-9`, `_` and `-`.
#[must_use]
pub fn is_valid_secret(secret: &str) -> bool {
    (1..=256).contains(&secret.len())
        && secret
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The `getWebhookInfo` answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookInfo {
    /// The webhook URL, empty when none is set (long polling).
    #[serde(default)]
    pub url: String,
    /// Whether a self-signed certificate was given.
    #[serde(default)]
    pub has_custom_certificate: bool,
    /// The number of updates waiting for delivery.
    #[serde(default)]
    pub pending_update_count: u64,
    /// The fixed IP address in use, if any.
    #[serde(default)]
    pub ip_address: Option<String>,
    /// Unix time of the last delivery error.
    #[serde(default)]
    pub last_error_date: Option<i64>,
    /// Description of the last delivery error.
    #[serde(default)]
    pub last_error_message: Option<String>,
    /// Unix time of the last failure to synchronize updates with the Telegram datacenters.
    #[serde(default)]
    pub last_synchronization_error_date: Option<i64>,
    /// The configured connection limit.
    #[serde(default)]
    pub max_connections: Option<u32>,
    /// The configured update type filter.
    #[serde(default)]
    pub allowed_updates: Option<Vec<String>>,
}

/// The `answerCallbackQuery` request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallbackAnswer {
    /// The id of the [`CallbackQuery`] being answered. Required.
    pub callback_query_id: String,
    /// An optional notification, up to 200 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Show the text as an alert dialog instead of a toast.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_alert: bool,
    /// A URL the client opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// How many seconds the client may cache the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_time: Option<u32>,
}

impl CallbackAnswer {
    /// An answer to the given callback query, which only stops the button's spinner.
    #[must_use]
    pub fn new(callback_query_id: impl Into<String>) -> Self {
        Self {
            callback_query_id: callback_query_id.into(),
            ..Self::default()
        }
    }

    /// Show a notification to the user.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Show the text as an alert dialog instead of a toast.
    #[must_use]
    pub fn show_alert(mut self, alert: bool) -> Self {
        self.show_alert = alert;
        self
    }

    /// Have the client open a URL.
    #[must_use]
    pub fn url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }

    /// Let the client cache the answer for this many seconds.
    #[must_use]
    pub fn cache_time(mut self, seconds: u32) -> Self {
        self.cache_time = Some(seconds);
        self
    }
}

/// Check the `X-Telegram-Bot-Api-Secret-Token` header value against the configured secret, in
/// constant time.
///
/// Verification is never skipped: an empty secret is refused, so configure one before serving a
/// webhook.
///
/// # Errors
///
/// [`WebhookError::MissingSecret`] when `secret` is empty, [`WebhookError::InvalidSecretToken`]
/// when the header is absent or does not match.
pub fn verify_secret_token(header: Option<&str>, secret: &str) -> Result<(), WebhookError> {
    if secret.is_empty() {
        return Err(WebhookError::MissingSecret);
    }

    match header {
        Some(token) if constant_time_eq(token.as_bytes(), secret.as_bytes()) => Ok(()),
        _ => Err(WebhookError::InvalidSecretToken),
    }
}

/// Compare two byte strings without stopping at the first difference. Only the length leaks.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let difference = left.iter().zip(right).fold(0_u8, |acc, (a, b)| acc | (a ^ b));

    std::hint::black_box(difference) == 0
}

/// Runs every check of a webhook request: method, secret token, body size and update JSON.
///
/// It is the framework-independent core of the webhook handlers. Answer
/// [`WebhookError::status`] when it fails, otherwise process the update and answer `200` (or
/// `500` when processing fails, so Telegram delivers the update again).
#[derive(Clone)]
pub struct WebhookVerifier {
    secret: String,
    max_body_bytes: usize,
}

impl std::fmt::Debug for WebhookVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookVerifier")
            .field(
                "secret",
                &if self.secret.is_empty() {
                    "<unset>"
                } else {
                    "<redacted>"
                },
            )
            .field("max_body_bytes", &self.max_body_bytes)
            .finish()
    }
}

impl WebhookVerifier {
    /// A verifier for the given secret token, with the default body limit.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            secret: secret.into(),
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
        }
    }

    /// Set the largest accepted body. `0` keeps the default.
    #[must_use]
    pub fn max_body_bytes(mut self, bytes: usize) -> Self {
        if bytes > 0 {
            self.max_body_bytes = bytes;
        }
        self
    }

    /// The largest accepted body, in bytes.
    #[must_use]
    pub fn body_limit(&self) -> usize {
        self.max_body_bytes
    }

    /// Check a request and parse its update.
    ///
    /// The checks run in this order: the method must be `POST`, the secret token header must
    /// match, the body must fit the limit and hold an update.
    ///
    /// # Errors
    ///
    /// The first [`WebhookError`] found; [`WebhookError::status`] gives the HTTP answer.
    pub fn verify(&self, method: &str, secret_header: Option<&str>, body: &[u8]) -> Result<Update, WebhookError> {
        if !method.eq_ignore_ascii_case("POST") {
            return Err(WebhookError::MethodNotAllowed);
        }

        verify_secret_token(secret_header, &self.secret)?;

        Update::parse_with_limit(body, self.max_body_bytes)
    }
}

/// Which optional field of an [`Update`] is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UpdateKind {
    /// A new message.
    Message,
    /// An edited message.
    EditedMessage,
    /// A new channel post.
    ChannelPost,
    /// An edited channel post.
    EditedChannelPost,
    /// An inline callback button press.
    CallbackQuery,
    /// A change of the bot's own membership of a chat.
    MyChatMember,
    /// An update type this crate does not model.
    Unknown,
}

impl UpdateKind {
    /// The Bot API field name, for example `"message"`; empty for [`Unknown`](Self::Unknown).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::EditedMessage => "edited_message",
            Self::ChannelPost => "channel_post",
            Self::EditedChannelPost => "edited_channel_post",
            Self::CallbackQuery => "callback_query",
            Self::MyChatMember => "my_chat_member",
            Self::Unknown => "",
        }
    }
}

impl std::fmt::Display for UpdateKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One incoming update. At most one optional field is set; fields Telegram sends that are not
/// modelled here are ignored.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Update {
    /// The update's sequence number. Telegram retries failed deliveries, so use it to process
    /// each update once.
    pub update_id: i64,
    /// A new message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<IncomingMessage>,
    /// An edited message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_message: Option<IncomingMessage>,
    /// A new channel post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_post: Option<IncomingMessage>,
    /// An edited channel post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_channel_post: Option<IncomingMessage>,
    /// An inline callback button press.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_query: Option<CallbackQuery>,
    /// A change of the bot's own membership of a chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub my_chat_member: Option<ChatMemberUpdated>,
}

impl Update {
    /// Parse one update from a JSON body of at most [`DEFAULT_MAX_BODY_BYTES`].
    ///
    /// # Errors
    ///
    /// [`WebhookError::BodyTooLarge`] for a longer body, [`WebhookError::InvalidUpdate`] for
    /// invalid JSON or a missing `update_id`.
    pub fn parse(body: &[u8]) -> Result<Self, WebhookError> {
        Self::parse_with_limit(body, DEFAULT_MAX_BODY_BYTES)
    }

    /// Parse one update from a JSON body of at most `limit` bytes.
    ///
    /// # Errors
    ///
    /// See [`parse`](Self::parse).
    pub fn parse_with_limit(body: &[u8], limit: usize) -> Result<Self, WebhookError> {
        if body.len() > limit {
            return Err(WebhookError::BodyTooLarge);
        }

        let update: Self =
            serde_json::from_slice(body).map_err(|error| WebhookError::InvalidUpdate(error.to_string()))?;

        if update.update_id == 0 {
            return Err(WebhookError::InvalidUpdate("missing update_id".to_owned()));
        }

        Ok(update)
    }

    /// Which field of the update is set.
    #[must_use]
    pub fn kind(&self) -> UpdateKind {
        if self.message.is_some() {
            UpdateKind::Message
        } else if self.edited_message.is_some() {
            UpdateKind::EditedMessage
        } else if self.channel_post.is_some() {
            UpdateKind::ChannelPost
        } else if self.edited_channel_post.is_some() {
            UpdateKind::EditedChannelPost
        } else if self.callback_query.is_some() {
            UpdateKind::CallbackQuery
        } else if self.my_chat_member.is_some() {
            UpdateKind::MyChatMember
        } else {
            UpdateKind::Unknown
        }
    }

    /// The message of a `message`, `edited_message`, `channel_post` or `edited_channel_post`
    /// update.
    #[must_use]
    pub fn any_message(&self) -> Option<&IncomingMessage> {
        self.message
            .as_ref()
            .or(self.edited_message.as_ref())
            .or(self.channel_post.as_ref())
            .or(self.edited_channel_post.as_ref())
    }

    /// The chat the update belongs to, if any.
    #[must_use]
    pub fn chat(&self) -> Option<&Chat> {
        if let Some(message) = self.any_message() {
            return message.chat.as_ref();
        }

        if let Some(query) = &self.callback_query {
            return query.message.as_ref().and_then(|message| message.chat.as_ref());
        }

        self.my_chat_member.as_ref().and_then(|member| member.chat.as_ref())
    }

    /// The id of the chat the update belongs to, or `None` when it has none (an unknown kind, or
    /// a callback from an inline message).
    #[must_use]
    pub fn chat_id(&self) -> Option<i64> {
        self.chat().map(|chat| chat.id)
    }
}

/// A message received from Telegram (the Bot API `Message` object).
///
/// Named so to keep it apart from [`TelegramMessage`](crate::TelegramMessage), the outgoing
/// message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IncomingMessage {
    /// The id of the message in its chat.
    pub message_id: i64,
    /// The sender, absent for channel posts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<User>,
    /// The chat the message belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<Chat>,
    /// Unix time the message was sent.
    #[serde(default)]
    pub date: i64,
    /// The text of a text message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The caption of a photo, document or other media.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// Entities (commands, links, mentions) in the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<MessageEntity>,
    /// The sizes of a photo, smallest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photo: Vec<PhotoSize>,
    /// A general file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<Document>,
    /// The message this one replies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_message: Option<Box<IncomingMessage>>,
}

/// A Telegram user or bot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// The user's id.
    pub id: i64,
    /// Whether this is a bot account.
    #[serde(default)]
    pub is_bot: bool,
    /// First name.
    #[serde(default)]
    pub first_name: String,
    /// Last name, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    /// Username without the `@`, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// IETF language tag of the user's client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language_code: Option<String>,
}

/// A chat: private, group, supergroup or channel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    /// The chat id; groups and channels are negative.
    pub id: i64,
    /// `private`, `group`, `supergroup` or `channel`.
    #[serde(default, rename = "type")]
    pub kind: String,
    /// Title of a group, supergroup or channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Public username, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// First name of the other party of a private chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_name: Option<String>,
    /// Last name of the other party of a private chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
}

/// A piece of special text, such as a bot command or a link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageEntity {
    /// For example `bot_command`, `mention`, `url` or `bold`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Start, in UTF-16 code units.
    pub offset: usize,
    /// Length, in UTF-16 code units.
    pub length: usize,
    /// Target of a `text_link` entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// One size of a photo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoSize {
    /// Identifies the file for `sendPhoto` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Width in pixels.
    #[serde(default)]
    pub width: u32,
    /// Height in pixels.
    #[serde(default)]
    pub height: u32,
    /// Size in bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
}

/// A general file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// Identifies the file for `sendDocument` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Original file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// MIME type the sender gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Size in bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
}

/// The press of an inline callback button. Answer it with
/// [`TelegramBot::answer_callback_query`](crate::TelegramBot::answer_callback_query).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CallbackQuery {
    /// The query id to answer.
    pub id: String,
    /// The user who pressed the button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<User>,
    /// The message the button was attached to, absent for inline messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<IncomingMessage>,
    /// The callback data of the button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// A change of a chat member's status. In `my_chat_member` updates it describes the bot itself,
/// for example being blocked or added to a group.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMemberUpdated {
    /// The chat the change happened in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<Chat>,
    /// The user who made the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<User>,
    /// Unix time of the change.
    #[serde(default)]
    pub date: i64,
    /// The membership before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_chat_member: Option<ChatMember>,
    /// The membership after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_chat_member: Option<ChatMember>,
}

/// The minimal membership: the user and the status, for example `member`, `administrator`,
/// `left` or `kicked`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMember {
    /// The member's status.
    #[serde(default)]
    pub status: String,
    /// The member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<User>,
}
