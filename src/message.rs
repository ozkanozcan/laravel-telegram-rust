//! The message builder (`TelegramMessage`) and the small value types it uses.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// A Telegram chat identifier: a numeric id, or an `@channelname` style username.
///
/// The PHP package accepts `string|int`; this is the typed equivalent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChatId {
    /// A numeric chat, group or channel id (groups and channels are negative).
    Id(i64),
    /// A public channel username such as `@mychannel`, or any other string Telegram accepts.
    Username(String),
}

impl ChatId {
    /// Parse a string, using [`ChatId::Id`] when it is a plain integer.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        let value = value.trim();

        value
            .parse::<i64>()
            .map_or_else(|_| Self::Username(value.to_owned()), Self::Id)
    }

    /// `true` for an empty username (nothing usable).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Username(name) if name.is_empty())
    }
}

impl fmt::Display for ChatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => write!(f, "{id}"),
            Self::Username(name) => f.write_str(name),
        }
    }
}

impl From<i64> for ChatId {
    fn from(id: i64) -> Self {
        Self::Id(id)
    }
}

impl From<i32> for ChatId {
    fn from(id: i32) -> Self {
        Self::Id(i64::from(id))
    }
}

impl From<&str> for ChatId {
    fn from(name: &str) -> Self {
        Self::Username(name.to_owned())
    }
}

impl From<String> for ChatId {
    fn from(name: String) -> Self {
        Self::Username(name)
    }
}

/// How Telegram parses the message text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ParseMode {
    /// `HTML`
    #[serde(rename = "HTML")]
    Html,
    /// `Markdown` (legacy)
    #[serde(rename = "Markdown")]
    Markdown,
    /// `MarkdownV2`
    #[serde(rename = "MarkdownV2")]
    MarkdownV2,
}

impl ParseMode {
    /// The value sent to Telegram.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Markdown => "Markdown",
            Self::MarkdownV2 => "MarkdownV2",
        }
    }
}

impl fmt::Display for ParseMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The value of `TELEGRAM_PARSE_MODE` was not `HTML`, `Markdown` or `MarkdownV2`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Unknown parse mode [{0}]. Use HTML, Markdown or MarkdownV2.")]
pub struct UnknownParseMode(pub String);

impl std::str::FromStr for ParseMode {
    type Err = UnknownParseMode;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "html" => Ok(Self::Html),
            "markdown" => Ok(Self::Markdown),
            "markdownv2" => Ok(Self::MarkdownV2),
            _ => Err(UnknownParseMode(value.to_owned())),
        }
    }
}

/// One inline keyboard button: either a URL button or a callback button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineButton {
    /// Label shown on the button.
    pub text: String,
    /// URL opened when the button is pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Data sent back to the bot when the button is pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_data: Option<String>,
}

impl InlineButton {
    /// A button that opens a URL.
    #[must_use]
    pub fn url(text: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            url: Some(url.into()),
            callback_data: None,
        }
    }

    /// A button that sends callback data to the bot.
    #[must_use]
    pub fn callback(text: impl Into<String>, callback_data: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            url: None,
            callback_data: Some(callback_data.into()),
        }
    }
}

/// Fluent builder for a Telegram `sendMessage` payload.
///
/// ```
/// use laravel_telegram::TelegramMessage;
///
/// let message = TelegramMessage::create("Hello <b>World</b>")
///     .html()
///     .button("Visit Site", "https://example.com")
///     .disable_preview();
///
/// assert_eq!(message.payload()["parse_mode"], "HTML");
/// ```
///
/// The message is `Serialize + Deserialize` so it can travel through a queue.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramMessage {
    #[serde(default)]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parse_mode: Option<ParseMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    disable_web_page_preview: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    disable_notification: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat_id: Option<ChatId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inline_keyboard: Vec<Vec<InlineButton>>,
}

impl TelegramMessage {
    /// An empty message (`text` unset).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a message with the given text (`TelegramMessage::create`).
    #[must_use]
    pub fn create(text: impl Into<String>) -> Self {
        Self::new().text(text)
    }

    /// Set the message text.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Alias of [`text`](Self::text) (`content`).
    #[must_use]
    pub fn content(self, text: impl Into<String>) -> Self {
        self.text(text)
    }

    /// Set the parse mode (`parseMode`).
    #[must_use]
    pub fn parse_mode(mut self, mode: ParseMode) -> Self {
        self.parse_mode = Some(mode);
        self
    }

    /// Use HTML parse mode.
    #[must_use]
    pub fn html(self) -> Self {
        self.parse_mode(ParseMode::Html)
    }

    /// Use Markdown parse mode.
    #[must_use]
    pub fn markdown(self) -> Self {
        self.parse_mode(ParseMode::Markdown)
    }

    /// Use MarkdownV2 parse mode (`markdownV2`).
    #[must_use]
    pub fn markdown_v2(self) -> Self {
        self.parse_mode(ParseMode::MarkdownV2)
    }

    /// Disable link previews in this message (`disablePreview()`).
    #[must_use]
    pub fn disable_preview(self) -> Self {
        self.set_disable_preview(true)
    }

    /// Set link previews on or off explicitly (`disablePreview($disable)`).
    ///
    /// An explicit `false` overrides a configured `TELEGRAM_DISABLE_PREVIEW=true`.
    #[must_use]
    pub fn set_disable_preview(mut self, disable: bool) -> Self {
        self.disable_web_page_preview = Some(disable);
        self
    }

    /// Send this message silently, without a notification sound (`silent()`).
    #[must_use]
    pub fn silent(self) -> Self {
        self.set_silent(true)
    }

    /// Set silent delivery on or off explicitly (`silent($silent)`).
    ///
    /// An explicit `false` overrides a configured `TELEGRAM_DISABLE_NOTIFICATION=true`.
    #[must_use]
    pub fn set_silent(mut self, silent: bool) -> Self {
        self.disable_notification = Some(silent);
        self
    }

    /// Override the recipient chat for this message (`to`).
    #[must_use]
    pub fn to(mut self, chat_id: impl Into<ChatId>) -> Self {
        self.chat_id = Some(chat_id.into());
        self
    }

    /// Add a URL button in a new row (`button`).
    #[must_use]
    pub fn button(self, text: impl Into<String>, url: impl Into<String>) -> Self {
        self.button_row([InlineButton::url(text, url)])
    }

    /// Add a callback button in a new row (`callbackButton`).
    #[must_use]
    pub fn callback_button(self, text: impl Into<String>, callback_data: impl Into<String>) -> Self {
        self.button_row([InlineButton::callback(text, callback_data)])
    }

    /// Add several buttons in one row (`buttonRow`).
    #[must_use]
    pub fn button_row(mut self, buttons: impl IntoIterator<Item = InlineButton>) -> Self {
        self.inline_keyboard.push(buttons.into_iter().collect());
        self
    }

    /// The message text, if one was set (`getText`).
    #[must_use]
    pub fn get_text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The parse mode set on this message, if any.
    #[must_use]
    pub fn get_parse_mode(&self) -> Option<ParseMode> {
        self.parse_mode
    }

    /// The chat override, if any (`getChatId`).
    #[must_use]
    pub fn get_chat_id(&self) -> Option<&ChatId> {
        self.chat_id.as_ref()
    }

    /// The inline keyboard rows.
    #[must_use]
    pub fn get_inline_keyboard(&self) -> &[Vec<InlineButton>] {
        &self.inline_keyboard
    }

    /// Build the Telegram API payload (`toArray`), without `chat_id`.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = Map::new();

        payload.insert("text".into(), Value::String(self.text.clone().unwrap_or_default()));

        if let Some(mode) = self.parse_mode {
            payload.insert("parse_mode".into(), Value::String(mode.as_str().to_owned()));
        }

        if let Some(disable) = self.disable_web_page_preview {
            payload.insert("disable_web_page_preview".into(), Value::Bool(disable));
        }

        if let Some(silent) = self.disable_notification {
            payload.insert("disable_notification".into(), Value::Bool(silent));
        }

        if !self.inline_keyboard.is_empty() {
            payload.insert(
                "reply_markup".into(),
                json!({ "inline_keyboard": self.inline_keyboard }),
            );
        }

        Value::Object(payload)
    }
}

impl From<&str> for TelegramMessage {
    fn from(text: &str) -> Self {
        Self::create(text)
    }
}

impl From<String> for TelegramMessage {
    fn from(text: String) -> Self {
        Self::create(text)
    }
}
