//! The message builder (`TelegramMessage`) and the small value types it uses.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::options::{SendOptions, parse_mode_options, shared_options};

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

/// One inline keyboard button: a URL, callback, Web App or disabled button.
///
/// Fields of the Bot API `InlineKeyboardButton` without a field of their own here (`web_app`,
/// `style`, `icon_custom_emoji_id`, `login_url`, `switch_inline_query`, ...) live in
/// [`extra`](Self::extra).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineButton {
    /// Label shown on the button.
    pub text: String,
    /// URL opened when the button is pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Data sent back to the bot when the button is pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_data: Option<String>,
    /// Every other `InlineKeyboardButton` field.
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl InlineButton {
    /// A button that opens a URL.
    #[must_use]
    pub fn url(text: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            url: Some(url.into()),
            ..Self::default()
        }
    }

    /// A button that sends callback data to the bot.
    #[must_use]
    pub fn callback(text: impl Into<String>, callback_data: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            callback_data: Some(callback_data.into()),
            ..Self::default()
        }
    }

    /// A button that opens a Web App at `url`.
    #[must_use]
    pub fn web_app(text: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
        .with("web_app", json!({ "url": url.into() }))
    }

    /// A disabled button that does nothing when pressed.
    #[must_use]
    pub fn disabled(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
        .with("disabled", Value::Object(Map::new()))
    }

    /// Set the button style: `danger` (red), `success` (green) or `primary` (blue).
    #[must_use]
    pub fn style(self, style: impl Into<String>) -> Self {
        self.with("style", style.into())
    }

    /// Show a custom emoji as the button icon.
    #[must_use]
    pub fn icon_custom_emoji_id(self, emoji_id: impl Into<String>) -> Self {
        self.with("icon_custom_emoji_id", emoji_id.into())
    }

    /// Set any other `InlineKeyboardButton` field.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.extra.insert(key.into(), value.into());
        self
    }
}

/// Telegram's limit for the text of one message, in characters.
pub const MAX_MESSAGE_LENGTH: usize = 4096;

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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    plain: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    disable_web_page_preview: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chunk_size: Option<usize>,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramMessage);
parse_mode_options!(TelegramMessage);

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

    /// Append a line: the text and a newline (`line`).
    #[must_use]
    pub fn line(mut self, line: impl AsRef<str>) -> Self {
        let text = self.text.get_or_insert_with(String::new);
        text.push_str(line.as_ref());
        text.push('\n');
        self
    }

    /// Append a line when `condition` is true (`lineIf`).
    #[must_use]
    pub fn line_if(self, condition: bool, line: impl AsRef<str>) -> Self {
        if condition { self.line(line) } else { self }
    }

    /// Append a line escaped for the parse mode set so far (`escapedLine`): the full special
    /// character set for MarkdownV2, `_`, `*`, `` ` `` and `[` for Markdown, nothing for HTML or no
    /// parse mode.
    /// Set the parse mode first.
    #[must_use]
    pub fn escaped_line(self, line: impl AsRef<str>) -> Self {
        let line = line.as_ref();
        let escaped = match self.parse_mode {
            Some(ParseMode::MarkdownV2) => Self::escape_markdown(&line.replace('\\', "\\\\")),
            Some(ParseMode::Markdown) => Self::escape_legacy_markdown(line),
            _ => line.to_owned(),
        };

        self.line(escaped)
    }

    /// Escape every MarkdownV2 special character with a backslash (`escapeMarkdown`).
    #[must_use]
    pub fn escape_markdown(text: &str) -> String {
        escape(text, "_*[]()~`>#+-=|{}.!")
    }

    /// Escape the characters legacy Markdown supports escaping: `_`, `*`, `` ` `` and `[`
    /// (`escapeLegacyMarkdown`).
    #[must_use]
    pub fn escape_legacy_markdown(text: &str) -> String {
        escape(text, "_*`[")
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

    /// Set explicit message entities instead of a parse mode (`entities`).
    #[must_use]
    pub fn entities(mut self, entities: Value) -> Self {
        self.options.param("entities", entities);
        self
    }

    /// Set the `LinkPreviewOptions` object (`linkPreviewOptions`).
    #[must_use]
    pub fn link_preview_options(mut self, options: Value) -> Self {
        self.options.param("link_preview_options", options);
        self
    }

    /// Split text longer than `limit` characters into several messages (`chunk`). The limit is
    /// capped at Telegram's 4,096; a split prefers the last newline, then the last space. The
    /// keyboard goes with the last message.
    #[must_use]
    pub fn chunk(mut self, limit: usize) -> Self {
        self.chunk_size = (limit > 0).then_some(limit);
        self
    }

    /// The chunk size set with [`chunk`](Self::chunk), if any.
    #[must_use]
    pub fn get_chunk_size(&self) -> Option<usize> {
        self.chunk_size
    }

    /// Whether the text is sent in chunks (`shouldChunk`).
    #[must_use]
    pub fn should_chunk(&self) -> bool {
        self.chunk_size.is_some()
    }

    /// The message text, if one was set (`getText`).
    #[must_use]
    pub fn get_text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The text split the way [`chunk`](Self::chunk) sends it: one part without a chunk size.
    #[must_use]
    pub fn text_chunks(&self) -> Vec<String> {
        let text = self.text.clone().unwrap_or_default();

        match self.chunk_size {
            Some(limit) => chunk_text(&text, limit),
            None => vec![text],
        }
    }

    pub(crate) fn disable_web_page_preview(&self) -> Option<bool> {
        self.disable_web_page_preview
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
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

        self.options.apply(&mut payload);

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

fn escape(text: &str, special: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for character in text.chars() {
        if special.contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }

    escaped
}

/// Split `text` into parts of at most `limit` characters (capped at 4,096), breaking at the last
/// newline, else the last space, else hard; the delimiter a split happens at is dropped. The PHP
/// package's `chunkStrings`.
#[must_use]
pub fn chunk_text(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.clamp(1, MAX_MESSAGE_LENGTH);
    let characters: Vec<char> = text.chars().collect();

    if characters.len() <= limit {
        return vec![text.to_owned()];
    }

    let mut chunks = Vec::new();
    let mut rest = &characters[..];

    while rest.len() > limit {
        let slice = &rest[..limit];
        let split = ['\n', ' '].iter().find_map(|delimiter| {
            slice
                .iter()
                .rposition(|character| character == delimiter)
                .filter(|&at| at > 0)
        });

        match split {
            Some(at) => {
                chunks.push(rest[..at].iter().collect());
                rest = &rest[at + 1..];
            }
            None => {
                chunks.push(slice.iter().collect());
                rest = &rest[limit..];
            }
        }
    }

    chunks.push(rest.iter().collect());

    chunks
}
