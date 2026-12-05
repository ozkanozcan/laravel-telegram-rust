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
use serde_json::{Map, Value};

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
    /// An incoming inline query.
    InlineQuery,
    /// The result of an inline query the user chose.
    ChosenInlineResult,
    /// An incoming shipping query (payments).
    ShippingQuery,
    /// An incoming pre-checkout query (payments).
    PreCheckoutQuery,
    /// A new state of a poll.
    Poll,
    /// A user changed their answer in a non-anonymous poll.
    PollAnswer,
    /// A change of a chat member's status.
    ChatMember,
    /// A request to join a chat.
    ChatJoinRequest,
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
            Self::InlineQuery => "inline_query",
            Self::ChosenInlineResult => "chosen_inline_result",
            Self::ShippingQuery => "shipping_query",
            Self::PreCheckoutQuery => "pre_checkout_query",
            Self::Poll => "poll",
            Self::PollAnswer => "poll_answer",
            Self::ChatMember => "chat_member",
            Self::ChatJoinRequest => "chat_join_request",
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
/// modelled here are kept in [`extra`](Self::extra).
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
    /// An incoming inline query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_query: Option<InlineQuery>,
    /// The result of an inline query the user chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_inline_result: Option<ChosenInlineResult>,
    /// An incoming shipping query, kept as JSON because payments are not modelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shipping_query: Option<Value>,
    /// An incoming pre-checkout query, kept as JSON because payments are not modelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_checkout_query: Option<Value>,
    /// A new state of a poll.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<Poll>,
    /// A user changed their answer in a non-anonymous poll.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll_answer: Option<PollAnswer>,
    /// A change of a chat member's status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_member: Option<ChatMemberUpdated>,
    /// A request to join a chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_join_request: Option<ChatJoinRequest>,
    /// Every other field of the update, kept as JSON (for example update types this crate does not
    /// model).
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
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
        } else if self.inline_query.is_some() {
            UpdateKind::InlineQuery
        } else if self.chosen_inline_result.is_some() {
            UpdateKind::ChosenInlineResult
        } else if self.shipping_query.is_some() {
            UpdateKind::ShippingQuery
        } else if self.pre_checkout_query.is_some() {
            UpdateKind::PreCheckoutQuery
        } else if self.poll.is_some() {
            UpdateKind::Poll
        } else if self.poll_answer.is_some() {
            UpdateKind::PollAnswer
        } else if self.chat_member.is_some() {
            UpdateKind::ChatMember
        } else if self.chat_join_request.is_some() {
            UpdateKind::ChatJoinRequest
        } else {
            UpdateKind::Unknown
        }
    }

    /// The Bot API name of the update's payload field, for example `"message"`. For an update
    /// type this crate does not model it is the first key of [`extra`](Self::extra); `None` when
    /// the update carries nothing.
    ///
    /// The equivalent of the PHP SDK `Update::objectType()`.
    #[must_use]
    pub fn object_type(&self) -> Option<&str> {
        match self.kind() {
            UpdateKind::Unknown => self.extra.keys().next().map(String::as_str),
            kind => Some(kind.as_str()),
        }
    }

    /// Whether the message of the update holds a bot command.
    #[must_use]
    pub fn has_command(&self) -> bool {
        self.any_message().is_some_and(IncomingMessage::has_command)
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

        if let Some(member) = &self.my_chat_member {
            return member.chat.as_ref();
        }

        if let Some(member) = &self.chat_member {
            return member.chat.as_ref();
        }

        self.chat_join_request
            .as_ref()
            .and_then(|request| request.chat.as_ref())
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
    /// The forum topic the message belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_thread_id: Option<i64>,
    /// Identifies the album a media message belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_group_id: Option<String>,
    /// The channel or anonymous group the message was sent on behalf of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_chat: Option<Chat>,
    /// Entities (commands, links, mentions) in the caption.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caption_entities: Vec<MessageEntity>,
    /// An audio file treated as music.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<Audio>,
    /// A video file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<Video>,
    /// A voice note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voice>,
    /// An animation (a GIF or a silent H.264 video).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<Animation>,
    /// A round video message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_note: Option<VideoNote>,
    /// A sticker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticker: Option<Sticker>,
    /// A shared contact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<Contact>,
    /// A shared location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// A shared venue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<Venue>,
    /// A native poll.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<Poll>,
    /// A dice with a random value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dice: Option<Dice>,
    /// The users that joined the chat, the bot itself included.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_chat_members: Vec<User>,
    /// The user that left the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_chat_member: Option<User>,
    /// Data sent by a Web App.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_app_data: Option<WebAppData>,
    /// The inline keyboard attached to the message, kept as JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_markup: Option<Value>,
    /// Every other field of the message, kept as JSON.
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl IncomingMessage {
    /// The entities of the text that are bot commands, such as `/start`.
    pub fn command_entities(&self) -> impl Iterator<Item = &MessageEntity> {
        self.entities.iter().filter(|entity| entity.kind == "bot_command")
    }

    /// Whether the text holds a bot command.
    #[must_use]
    pub fn has_command(&self) -> bool {
        self.command_entities().next().is_some()
    }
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

/// An incoming inline query.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineQuery {
    /// The query id to answer.
    pub id: String,
    /// The user who sent the query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<User>,
    /// The text of the query, up to 256 characters.
    #[serde(default)]
    pub query: String,
    /// The offset of the results to return.
    #[serde(default)]
    pub offset: String,
    /// The type of the chat the query was sent from, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_type: Option<String>,
}

/// The result of an inline query that the user chose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenInlineResult {
    /// The id of the chosen result.
    pub result_id: String,
    /// The user who chose the result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<User>,
    /// The query that was used to obtain the result.
    #[serde(default)]
    pub query: String,
    /// Identifies the sent inline message, to edit it later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_message_id: Option<String>,
}

/// A request to join a chat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatJoinRequest {
    /// The chat the user wants to join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<Chat>,
    /// The user who sent the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<User>,
    /// The id of a private chat with the user, usable for 5 minutes to reach them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_chat_id: Option<i64>,
    /// Unix time of the request.
    #[serde(default)]
    pub date: i64,
    /// The user's bio, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
    /// The invite link the user used, kept as JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_link: Option<Value>,
}

/// An answer of a user in a non-anonymous poll.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollAnswer {
    /// The id of the poll.
    pub poll_id: String,
    /// The user who answered, absent when the voter is a chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<User>,
    /// The chat that voted anonymously.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voter_chat: Option<Chat>,
    /// The zero-based indexes of the chosen options, empty when the vote was retracted.
    #[serde(default)]
    pub option_ids: Vec<u32>,
}

/// One answer option of a [`Poll`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollOption {
    /// The option text.
    #[serde(default)]
    pub text: String,
    /// How many users voted for the option.
    #[serde(default)]
    pub voter_count: u32,
}

/// A native poll.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Poll {
    /// The poll id.
    pub id: String,
    /// The poll question.
    #[serde(default)]
    pub question: String,
    /// The answer options.
    #[serde(default)]
    pub options: Vec<PollOption>,
    /// How many users voted in total.
    #[serde(default)]
    pub total_voter_count: u32,
    /// Whether the poll is closed.
    #[serde(default)]
    pub is_closed: bool,
    /// Whether the poll is anonymous.
    #[serde(default)]
    pub is_anonymous: bool,
    /// `regular` or `quiz`.
    #[serde(default, rename = "type")]
    pub kind: String,
    /// Whether several answers are allowed.
    #[serde(default)]
    pub allows_multiple_answers: bool,
    /// The zero-based index of the correct option of a quiz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correct_option_id: Option<u32>,
    /// The text shown after a wrong answer of a quiz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
}

/// An audio file treated as music.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Audio {
    /// Identifies the file for `sendAudio` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    /// Performer of the audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performer: Option<String>,
    /// Title of the audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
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

/// A video file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    /// Identifies the file for `sendVideo` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Height in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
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

/// A voice note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voice {
    /// Identifies the file for `sendVoice` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    /// MIME type the sender gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Size in bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
}

/// An animation (a GIF or a silent H.264 video).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Animation {
    /// Identifies the file for `sendAnimation` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Height in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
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

/// A round video message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoNote {
    /// Identifies the file for `sendVideoNote` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// Width and height of the square video, in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
    /// Duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    /// Size in bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
}

/// A sticker.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sticker {
    /// Identifies the file for `sendSticker` and `getFile`.
    pub file_id: String,
    /// Stable across bots; cannot be used to download.
    #[serde(default)]
    pub file_unique_id: String,
    /// `regular`, `mask` or `custom_emoji`.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Height in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Whether the sticker is animated.
    #[serde(default)]
    pub is_animated: bool,
    /// Whether the sticker is a video sticker.
    #[serde(default)]
    pub is_video: bool,
    /// The emoji associated with the sticker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    /// The name of the sticker set it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_name: Option<String>,
    /// Size in bytes, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
}

/// A shared phone contact.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    /// The phone number.
    #[serde(default)]
    pub phone_number: String,
    /// First name.
    #[serde(default)]
    pub first_name: String,
    /// Last name, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    /// The contact's Telegram user id, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<i64>,
    /// Additional data in vCard form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcard: Option<String>,
}

/// A point on the map.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Location {
    /// Latitude in degrees.
    #[serde(default)]
    pub latitude: f64,
    /// Longitude in degrees.
    #[serde(default)]
    pub longitude: f64,
    /// Radius of uncertainty in meters, 0 to 1500.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizontal_accuracy: Option<f64>,
    /// How long, in seconds, the location can be updated after it was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_period: Option<u32>,
    /// The direction of movement in degrees, 1 to 360.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<u32>,
    /// The maximum distance, in meters, for proximity alerts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proximity_alert_radius: Option<u32>,
}

/// A venue.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Venue {
    /// The venue location.
    #[serde(default)]
    pub location: Location,
    /// Name of the venue.
    #[serde(default)]
    pub title: String,
    /// Address of the venue.
    #[serde(default)]
    pub address: String,
    /// Foursquare identifier of the venue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foursquare_id: Option<String>,
    /// Foursquare type of the venue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foursquare_type: Option<String>,
    /// Google Places identifier of the venue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_place_id: Option<String>,
    /// Google Places type of the venue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_place_type: Option<String>,
}

/// A dice with a random value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dice {
    /// The emoji the dice is based on.
    #[serde(default)]
    pub emoji: String,
    /// The value of the dice.
    #[serde(default)]
    pub value: u32,
}

/// Data sent by a Web App.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebAppData {
    /// The data. Treat it as untrusted input.
    #[serde(default)]
    pub data: String,
    /// The text of the keyboard button that opened the Web App.
    #[serde(default)]
    pub button_text: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Update {
        Update::parse(json.as_bytes()).expect("a valid update")
    }

    #[test]
    fn inline_query_and_chosen_result() {
        let update = parse(
            r#"{"update_id":1,"inline_query":{"id":"q1","from":{"id":7,"is_bot":false,"first_name":"Ada"},"query":"cats","offset":"","chat_type":"sender"}}"#,
        );
        assert_eq!(update.kind(), UpdateKind::InlineQuery);
        assert_eq!(update.object_type(), Some("inline_query"));
        assert_eq!(update.chat_id(), None);
        assert!(!update.has_command());
        let query = update.inline_query.unwrap();
        assert_eq!(query.query, "cats");
        assert_eq!(query.chat_type.as_deref(), Some("sender"));

        let update = parse(
            r#"{"update_id":2,"chosen_inline_result":{"result_id":"r1","from":{"id":7},"query":"cats","inline_message_id":"abc"}}"#,
        );
        assert_eq!(update.kind(), UpdateKind::ChosenInlineResult);
        assert_eq!(update.object_type(), Some("chosen_inline_result"));
        assert_eq!(
            update.chosen_inline_result.unwrap().inline_message_id.as_deref(),
            Some("abc")
        );
    }

    #[test]
    fn payment_queries_stay_json() {
        let update = parse(r#"{"update_id":3,"shipping_query":{"id":"s1","invoice_payload":"p"}}"#);
        assert_eq!(update.kind(), UpdateKind::ShippingQuery);
        assert_eq!(update.object_type(), Some("shipping_query"));
        assert_eq!(update.shipping_query.unwrap()["id"], "s1");

        let update = parse(r#"{"update_id":4,"pre_checkout_query":{"id":"c1","currency":"EUR","total_amount":100}}"#);
        assert_eq!(update.kind(), UpdateKind::PreCheckoutQuery);
        assert_eq!(update.object_type(), Some("pre_checkout_query"));
        assert_eq!(update.pre_checkout_query.unwrap()["total_amount"], 100);
    }

    #[test]
    fn poll_and_poll_answer() {
        let update = parse(
            r#"{"update_id":5,"poll":{"id":"p1","question":"Lunch?","options":[{"text":"Soup","voter_count":2},{"text":"Pizza","voter_count":1}],"total_voter_count":3,"is_closed":false,"is_anonymous":true,"type":"quiz","allows_multiple_answers":false,"correct_option_id":1,"explanation":"Because"}}"#,
        );
        assert_eq!(update.kind(), UpdateKind::Poll);
        assert_eq!(update.object_type(), Some("poll"));
        let poll = update.poll.unwrap();
        assert_eq!(poll.kind, "quiz");
        assert_eq!(poll.options[1].text, "Pizza");
        assert_eq!(poll.correct_option_id, Some(1));

        let update = parse(
            r#"{"update_id":6,"poll_answer":{"poll_id":"p1","user":{"id":7,"first_name":"Ada"},"option_ids":[0,2]}}"#,
        );
        assert_eq!(update.kind(), UpdateKind::PollAnswer);
        assert_eq!(update.object_type(), Some("poll_answer"));
        assert_eq!(update.poll_answer.unwrap().option_ids, vec![0, 2]);
    }

    #[test]
    fn chat_member_and_join_request_have_a_chat() {
        let update = parse(
            r#"{"update_id":7,"chat_member":{"chat":{"id":-100,"type":"supergroup"},"from":{"id":7},"date":1,"old_chat_member":{"status":"member"},"new_chat_member":{"status":"left"}}}"#,
        );
        assert_eq!(update.kind(), UpdateKind::ChatMember);
        assert_eq!(update.object_type(), Some("chat_member"));
        assert_eq!(update.chat_id(), Some(-100));

        let update = parse(
            r#"{"update_id":8,"chat_join_request":{"chat":{"id":-200,"type":"channel"},"from":{"id":7},"user_chat_id":7,"date":1,"bio":"hi","invite_link":{"invite_link":"https://t.me/+x"}}}"#,
        );
        assert_eq!(update.kind(), UpdateKind::ChatJoinRequest);
        assert_eq!(update.object_type(), Some("chat_join_request"));
        assert_eq!(update.chat_id(), Some(-200));
        let request = update.chat_join_request.unwrap();
        assert_eq!(request.user_chat_id, Some(7));
        assert_eq!(request.bio.as_deref(), Some("hi"));
        assert!(request.invite_link.is_some());
    }

    #[test]
    fn message_media_and_service_fields() {
        let update = parse(
            r#"{"update_id":9,"message":{"message_id":1,"chat":{"id":5,"type":"private"},"date":1,
            "message_thread_id":3,"media_group_id":"g","sender_chat":{"id":-9,"type":"channel"},
            "contact":{"phone_number":"+1","first_name":"Bob","user_id":4},
            "location":{"latitude":1.5,"longitude":-2.5,"horizontal_accuracy":10.5},
            "poll":{"id":"p","question":"q","options":[],"type":"regular"},
            "dice":{"emoji":"🎲","value":6},
            "sticker":{"file_id":"f","file_unique_id":"u","type":"regular","emoji":"😀","set_name":"s","is_animated":true},
            "new_chat_members":[{"id":1,"first_name":"A"}],"left_chat_member":{"id":2},
            "web_app_data":{"data":"d","button_text":"b"},"reply_markup":{"inline_keyboard":[]},
            "forward_origin":{"type":"user"}}}"#,
        );
        assert_eq!(update.kind(), UpdateKind::Message);
        assert_eq!(update.object_type(), Some("message"));
        assert_eq!(update.chat_id(), Some(5));
        let message = update.message.unwrap();
        assert_eq!(message.message_thread_id, Some(3));
        assert_eq!(message.contact.unwrap().user_id, Some(4));
        let location = message.location.unwrap();
        assert!((location.latitude - 1.5).abs() < f64::EPSILON);
        assert_eq!(location.horizontal_accuracy, Some(10.5));
        assert_eq!(message.poll.unwrap().kind, "regular");
        assert_eq!(message.dice.unwrap().value, 6);
        let sticker = message.sticker.unwrap();
        assert!(sticker.is_animated);
        assert_eq!(sticker.set_name.as_deref(), Some("s"));
        assert_eq!(message.new_chat_members.len(), 1);
        assert_eq!(message.left_chat_member.unwrap().id, 2);
        assert_eq!(message.web_app_data.unwrap().button_text, "b");
        assert!(message.reply_markup.is_some());
        assert_eq!(message.extra["forward_origin"]["type"], "user");
    }

    #[test]
    fn venue_and_media_files() {
        let update = parse(
            r#"{"update_id":10,"message":{"message_id":1,"chat":{"id":5,"type":"private"},"date":1,
            "venue":{"location":{"latitude":1.0,"longitude":2.0},"title":"T","address":"A","foursquare_id":"f"},
            "audio":{"file_id":"a","duration":3,"performer":"P","title":"T"},
            "video":{"file_id":"v","width":1,"height":2,"duration":3},
            "voice":{"file_id":"vo","duration":3},
            "animation":{"file_id":"an"},"video_note":{"file_id":"vn","length":240,"duration":2}}}"#,
        );
        let message = update.message.unwrap();
        assert_eq!(message.venue.unwrap().foursquare_id.as_deref(), Some("f"));
        assert_eq!(message.audio.unwrap().performer.as_deref(), Some("P"));
        assert_eq!(message.video.unwrap().height, Some(2));
        assert_eq!(message.voice.unwrap().duration, Some(3));
        assert_eq!(message.animation.unwrap().file_id, "an");
        assert_eq!(message.video_note.unwrap().length, Some(240));
    }

    #[test]
    fn commands_are_detected() {
        let update = parse(
            r#"{"update_id":11,"message":{"message_id":1,"chat":{"id":5,"type":"private"},"date":1,"text":"/start hi","entities":[{"type":"bot_command","offset":0,"length":6}]}}"#,
        );
        assert!(update.has_command());
        let message = update.message.unwrap();
        assert!(message.has_command());
        assert_eq!(message.command_entities().count(), 1);

        let update = parse(
            r#"{"update_id":12,"message":{"message_id":1,"chat":{"id":5,"type":"private"},"date":1,"text":"hi","entities":[{"type":"bold","offset":0,"length":2}]}}"#,
        );
        assert!(!update.has_command());
    }

    #[test]
    fn unknown_update_types_are_kept_in_extra() {
        let update = parse(r#"{"update_id":5,"message_reaction":{"x":1}}"#);
        assert_eq!(update.kind(), UpdateKind::Unknown);
        assert_eq!(update.object_type(), Some("message_reaction"));
        assert_eq!(update.extra["message_reaction"]["x"], 1);
        assert_eq!(update.chat_id(), None);

        let empty = parse(r#"{"update_id":6}"#);
        assert_eq!(empty.object_type(), None);
    }

    #[test]
    fn invalid_updates_are_still_refused() {
        assert!(Update::parse(br#"{"message":{}}"#).is_err());
        assert!(Update::parse(br#"{"update_id":0,"message_reaction":{}}"#).is_err());
        assert!(Update::parse(br#"{"update_id":9,"message":{}}"#).is_err());
    }

    #[test]
    fn extra_round_trips() {
        let update = parse(r#"{"update_id":5,"message_reaction":{"x":1}}"#);
        let json = serde_json::to_value(&update).unwrap();
        assert_eq!(json["message_reaction"]["x"], 1);
        assert_eq!(json["update_id"], 5);
    }
}
