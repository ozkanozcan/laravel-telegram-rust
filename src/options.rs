//! Options shared by every outgoing message type (`TelegramBase` and `HasSharedLogic` in the PHP
//! notification channel): recipient, bot selection, keyboards, delivery flags and extra parameters.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::message::{ChatId, InlineButton};

/// Which reply markup a message sends. The last keyboard method called wins, like in the PHP
/// package, where each call rebuilds `reply_markup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MarkupKind {
    /// The inline keyboard built with the `button` methods.
    Inline,
    /// The reply keyboard built with the `keyboard` methods.
    Keyboard,
    /// A markup given as JSON with `keyboard_markup`.
    Custom,
}

/// One button of a reply keyboard (the keyboard shown in place of the user's keyboard).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardButton {
    /// Label shown on the button, sent as a message when pressed.
    pub text: String,
    /// Send the user's phone number as a contact when pressed (private chats only).
    #[serde(default)]
    pub request_contact: bool,
    /// Send the user's location when pressed (private chats only).
    #[serde(default)]
    pub request_location: bool,
    /// Any other `KeyboardButton` field, such as `request_poll` or `web_app`.
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl KeyboardButton {
    /// A button that sends its label.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// Ask for the user's phone number when pressed.
    #[must_use]
    pub fn request_contact(mut self, request: bool) -> Self {
        self.request_contact = request;
        self
    }

    /// Ask for the user's location when pressed.
    #[must_use]
    pub fn request_location(mut self, request: bool) -> Self {
        self.request_location = request;
        self
    }

    /// Set any other `KeyboardButton` field.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.extra.insert(key.into(), value.into());
        self
    }
}

/// The options every message type shares. Serialized flat, so a [`TelegramMessage`] keeps the
/// JSON shape it had before these options existed.
///
/// [`TelegramMessage`]: crate::TelegramMessage
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SendOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) chat_id: Option<ChatId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) disable_notification: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) inline_keyboard: Vec<Vec<InlineButton>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) bot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) button_columns: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) keyboard: Vec<KeyboardButton>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) keyboard_columns: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) custom_markup: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) markup: Option<MarkupKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) force_reply: Option<bool>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub(crate) ephemeral: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub(crate) params: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) send_when: Option<bool>,
}

impl fmt::Debug for SendOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendOptions")
            .field("chat_id", &self.chat_id)
            .field("disable_notification", &self.disable_notification)
            .field("inline_keyboard", &self.inline_keyboard)
            .field("bot", &self.bot)
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .field("button_columns", &self.button_columns)
            .field("keyboard", &self.keyboard)
            .field("keyboard_columns", &self.keyboard_columns)
            .field("custom_markup", &self.custom_markup)
            .field("markup", &self.markup)
            .field("force_reply", &self.force_reply)
            .field("ephemeral", &self.ephemeral)
            .field("params", &self.params)
            .field("send_when", &self.send_when)
            .finish()
    }
}

/// The reply keyboard's default number of buttons per row, as in the PHP package.
const DEFAULT_KEYBOARD_COLUMNS: usize = 2;

impl SendOptions {
    pub(crate) fn push_inline_row(&mut self, row: Vec<InlineButton>) {
        self.inline_keyboard.push(row);

        // `None` already means the inline keyboard; keeping it so leaves 0.1 messages unchanged.
        if self.markup.is_some() {
            self.markup = Some(MarkupKind::Inline);
        }
    }

    pub(crate) fn push_keyboard_button(&mut self, button: KeyboardButton) {
        self.keyboard.push(button);
        self.markup = Some(MarkupKind::Keyboard);
    }

    pub(crate) fn set_custom_markup(&mut self, markup: Value) {
        self.custom_markup = Some(markup);
        self.markup = Some(MarkupKind::Custom);
    }

    pub(crate) fn param(&mut self, key: &str, value: impl Into<Value>) {
        self.params.insert(key.to_owned(), value.into());
    }

    pub(crate) fn can_send(&self) -> bool {
        self.send_when.unwrap_or(true)
    }

    /// The inline keyboard rows as sent: re-chunked when a column count is set.
    pub(crate) fn inline_rows(&self) -> Vec<Vec<InlineButton>> {
        match self.button_columns {
            Some(columns) => chunk(self.inline_keyboard.iter().flatten().cloned().collect(), columns),
            None => self.inline_keyboard.clone(),
        }
    }

    /// The `reply_markup` value, if the message has a keyboard.
    pub(crate) fn reply_markup(&self) -> Option<Value> {
        let kind = self
            .markup
            .or_else(|| (!self.inline_keyboard.is_empty()).then_some(MarkupKind::Inline))?;

        let mut markup = match kind {
            MarkupKind::Inline if self.inline_keyboard.is_empty() => return None,
            MarkupKind::Inline => json!({ "inline_keyboard": self.inline_rows() }),
            MarkupKind::Keyboard if self.keyboard.is_empty() => return None,
            MarkupKind::Keyboard => json!({
                "keyboard": chunk(
                    self.keyboard.clone(),
                    self.keyboard_columns.unwrap_or(DEFAULT_KEYBOARD_COLUMNS),
                ),
                "one_time_keyboard": true,
                "resize_keyboard": true,
            }),
            MarkupKind::Custom => self.custom_markup.clone()?,
        };

        if let (Some(force), Some(object)) = (self.force_reply, markup.as_object_mut())
            && (object.contains_key("inline_keyboard") || object.contains_key("keyboard"))
        {
            object.insert("force_reply".into(), Value::Bool(force));
        }

        Some(markup)
    }

    /// Add the shared options to a payload. Extra parameters go last, so `options(..)` overrides
    /// anything, like `array_merge` in the PHP package.
    pub(crate) fn apply(&self, payload: &mut Map<String, Value>) {
        if let Some(silent) = self.disable_notification {
            payload.insert("disable_notification".into(), Value::Bool(silent));
        }

        if let Some(markup) = self.reply_markup() {
            payload.insert("reply_markup".into(), markup);
        }

        if !self.ephemeral.is_empty() {
            payload.insert(
                "ephemeral_message_parameters".into(),
                Value::Object(self.ephemeral.clone()),
            );
        }

        for (key, value) in &self.params {
            payload.insert(key.clone(), value.clone());
        }
    }
}

fn chunk<T>(items: Vec<T>, columns: usize) -> Vec<Vec<T>> {
    let columns = columns.max(1);
    let mut rows = Vec::new();
    let mut row = Vec::with_capacity(columns);

    for item in items {
        row.push(item);

        if row.len() == columns {
            rows.push(std::mem::replace(&mut row, Vec::with_capacity(columns)));
        }
    }

    if !row.is_empty() {
        rows.push(row);
    }

    rows
}

/// The builder methods every message type shares, generated on a type with an
/// `options: SendOptions` field and a `payload()` method.
macro_rules! shared_options {
    ($type:ty) => {
        impl $type {
            /// Set the recipient chat (`to`). It wins over the notifiable's route and the
            /// configured default chat.
            #[must_use]
            pub fn to(mut self, chat_id: impl Into<$crate::ChatId>) -> Self {
                self.options.chat_id = Some(chat_id.into());
                self
            }

            /// The recipient chat set with [`to`](Self::to), if any (`getChatId`).
            #[must_use]
            pub fn get_chat_id(&self) -> Option<&$crate::ChatId> {
                self.options.chat_id.as_ref()
            }

            /// Whether no recipient chat is set (`toNotGiven`).
            #[must_use]
            pub fn to_not_given(&self) -> bool {
                self.options.chat_id.is_none()
            }

            /// Send with the named bot of the [`BotsManager`]($crate::BotsManager) instead of the
            /// default bot.
            #[must_use]
            pub fn bot(mut self, name: impl Into<String>) -> Self {
                self.options.bot = Some(name.into());
                self
            }

            /// The bot name set with [`bot`](Self::bot), if any.
            #[must_use]
            pub fn get_bot(&self) -> Option<&str> {
                self.options.bot.as_deref()
            }

            /// Send with this bot token instead of the configured one (`token`). The token is
            /// redacted from `Debug` output; it is stored with queued notifications, which the
            /// framework encrypts.
            #[must_use]
            pub fn token(mut self, token: impl Into<String>) -> Self {
                self.options.token = Some(token.into());
                self
            }

            /// Whether a token override is set (`hasToken`).
            #[must_use]
            pub fn has_token(&self) -> bool {
                self.options.token.is_some()
            }

            /// Send silently, without a notification sound (`silent()`).
            #[must_use]
            pub fn silent(self) -> Self {
                self.set_silent(true)
            }

            /// Set silent delivery on or off explicitly (`silent($silent)`). An explicit `false`
            /// overrides a configured `TELEGRAM_DISABLE_NOTIFICATION=true`.
            #[must_use]
            pub fn set_silent(mut self, silent: bool) -> Self {
                self.options.disable_notification = Some(silent);
                self
            }

            /// Alias of [`set_silent`](Self::set_silent) (`disableNotification`).
            #[must_use]
            pub fn disable_notification(self, disable: bool) -> Self {
                self.set_silent(disable)
            }

            /// Protect the message from forwarding and saving (`protectContent`).
            #[must_use]
            pub fn protect_content(mut self, protect: bool) -> Self {
                self.options.param("protect_content", protect);
                self
            }

            /// Send to a forum topic or thread (`messageThreadId`).
            #[must_use]
            pub fn message_thread_id(mut self, thread_id: i64) -> Self {
                self.options.param("message_thread_id", thread_id);
                self
            }

            /// Send on behalf of a connected business account (`businessConnectionId`).
            #[must_use]
            pub fn business_connection_id(mut self, id: impl Into<String>) -> Self {
                self.options.param("business_connection_id", id.into());
                self
            }

            /// Send to a channel direct messages topic (`directMessagesTopicId`).
            #[must_use]
            pub fn direct_messages_topic_id(mut self, topic_id: i64) -> Self {
                self.options.param("direct_messages_topic_id", topic_id);
                self
            }

            /// Allow paid high-throughput broadcasting (`allowPaidBroadcast`).
            #[must_use]
            pub fn allow_paid_broadcast(mut self, allow: bool) -> Self {
                self.options.param("allow_paid_broadcast", allow);
                self
            }

            /// Add a message effect, private chats only (`messageEffectId`).
            #[must_use]
            pub fn message_effect_id(mut self, effect_id: impl Into<String>) -> Self {
                self.options.param("message_effect_id", effect_id.into());
                self
            }

            /// Set the `ReplyParameters` object (`replyParameters`).
            #[must_use]
            pub fn reply_parameters(mut self, parameters: serde_json::Value) -> Self {
                self.options.param("reply_parameters", parameters);
                self
            }

            /// Set the `SuggestedPostParameters` object (`suggestedPostParameters`).
            #[must_use]
            pub fn suggested_post_parameters(mut self, parameters: serde_json::Value) -> Self {
                self.options.param("suggested_post_parameters", parameters);
                self
            }

            /// Merge entries into the `EphemeralMessageParameters` object
            /// (`ephemeralMessageParameters`). Repeated calls add to what is set so far.
            #[must_use]
            pub fn ephemeral_message_parameters(
                mut self,
                parameters: serde_json::Map<String, serde_json::Value>,
            ) -> Self {
                self.options.ephemeral.extend(parameters);
                self
            }

            /// Send an ephemeral message only this user sees (`receiverUserId`).
            #[must_use]
            pub fn receiver_user_id(mut self, user_id: i64) -> Self {
                self.options
                    .ephemeral
                    .insert("receiver_user_id".into(), user_id.into());
                self
            }

            /// Send an ephemeral message in answer to this callback query (`callbackQueryId`).
            #[must_use]
            pub fn callback_query_id(mut self, callback_query_id: impl Into<String>) -> Self {
                self.options
                    .ephemeral
                    .insert("callback_query_id".into(), callback_query_id.into().into());
                self
            }

            /// Show the ephemeral message in place of the original one
            /// (`replaceCallbackQueryMessage`).
            #[must_use]
            pub fn replace_callback_query_message(mut self, replace: bool) -> Self {
                self.options
                    .ephemeral
                    .insert("replace_callback_query_message".into(), replace.into());
                self
            }

            /// Add or override request parameters (`options`). They are applied last, so they
            /// win over anything the builder set.
            #[must_use]
            pub fn options(mut self, options: serde_json::Map<String, serde_json::Value>) -> Self {
                self.options.params.extend(options);
                self
            }

            /// Add or override one request parameter.
            #[must_use]
            pub fn option(mut self, key: impl Into<String>, value: impl Into<serde_json::Value>) -> Self {
                self.options.params.insert(key.into(), value.into());
                self
            }

            /// Add a URL button in a new row (`button`).
            #[must_use]
            pub fn button(self, text: impl Into<String>, url: impl Into<String>) -> Self {
                self.button_row([$crate::InlineButton::url(text, url)])
            }

            /// Add a callback button in a new row (`callbackButton`).
            #[must_use]
            pub fn callback_button(self, text: impl Into<String>, callback_data: impl Into<String>) -> Self {
                self.button_row([$crate::InlineButton::callback(text, callback_data)])
            }

            /// Alias of [`callback_button`](Self::callback_button) (`buttonWithCallback`).
            #[must_use]
            pub fn button_with_callback(self, text: impl Into<String>, callback_data: impl Into<String>) -> Self {
                self.callback_button(text, callback_data)
            }

            /// Add a button that opens a Web App, in a new row (`buttonWithWebApp`).
            #[must_use]
            pub fn button_with_web_app(self, text: impl Into<String>, url: impl Into<String>) -> Self {
                self.button_row([$crate::InlineButton::web_app(text, url)])
            }

            /// Add a disabled button that does nothing, in a new row (`disabledButton`).
            #[must_use]
            pub fn disabled_button(self, text: impl Into<String>) -> Self {
                self.button_row([$crate::InlineButton::disabled(text)])
            }

            /// Add several buttons in one row (`buttonRow`).
            #[must_use]
            pub fn button_row(mut self, buttons: impl IntoIterator<Item = $crate::InlineButton>) -> Self {
                self.options.push_inline_row(buttons.into_iter().collect());
                self
            }

            /// Lay the inline buttons out in rows of `columns` buttons, ignoring the rows they were
            /// added in. This is the PHP package's `$columns` argument; it applies to every
            /// inline button of the message.
            #[must_use]
            pub fn columns(mut self, columns: usize) -> Self {
                self.options.button_columns = Some(columns.max(1));
                self
            }

            /// The inline keyboard rows, as added.
            #[must_use]
            pub fn get_inline_keyboard(&self) -> &[Vec<$crate::InlineButton>] {
                &self.options.inline_keyboard
            }

            /// Add a reply keyboard button (`keyboard`). The keyboard is one-time and resized,
            /// with two buttons per row unless [`keyboard_columns`](Self::keyboard_columns) says
            /// otherwise.
            #[must_use]
            pub fn keyboard(self, text: impl Into<String>) -> Self {
                self.keyboard_button($crate::KeyboardButton::new(text))
            }

            /// Add a reply keyboard button with options, such as a contact or location request.
            #[must_use]
            pub fn keyboard_button(mut self, button: $crate::KeyboardButton) -> Self {
                self.options.push_keyboard_button(button);
                self
            }

            /// Set how many reply keyboard buttons go in one row (default 2).
            #[must_use]
            pub fn keyboard_columns(mut self, columns: usize) -> Self {
                self.options.keyboard_columns = Some(columns.max(1));
                self
            }

            /// Use this reply markup as is (`keyboardMarkup`), for example a `ReplyKeyboardRemove`.
            #[must_use]
            pub fn keyboard_markup(mut self, markup: serde_json::Value) -> Self {
                self.options.set_custom_markup(markup);
                self
            }

            /// Show the reply interface with the keyboard (`forceReply`). Applies to inline and
            /// reply keyboard markups.
            #[must_use]
            pub fn force_reply(mut self, force: bool) -> Self {
                self.options.force_reply = Some(force);
                self
            }

            /// Send only when `condition` is true (`sendWhen`). The notification channel and
            /// `deliver` skip a message whose condition is false.
            #[must_use]
            pub fn send_when(mut self, condition: bool) -> Self {
                self.options.send_when = Some(condition);
                self
            }

            /// Whether the message passes its [`send_when`](Self::send_when) condition
            /// (`canSend`).
            #[must_use]
            pub fn can_send(&self) -> bool {
                self.options.can_send()
            }

            /// One value of the request payload, if set (`getPayloadValue`).
            #[must_use]
            pub fn get_payload_value(&self, key: &str) -> Option<serde_json::Value> {
                if key == "chat_id" {
                    return self.options.chat_id.as_ref().map(|chat| serde_json::json!(chat));
                }

                self.payload().get(key).cloned()
            }
        }
    };
}

/// Parse mode methods for the types that send text or captions.
macro_rules! parse_mode_options {
    ($type:ty) => {
        impl $type {
            /// Set the parse mode (`parseMode`).
            #[must_use]
            pub fn parse_mode(mut self, mode: $crate::ParseMode) -> Self {
                self.parse_mode = Some(mode);
                self.plain = false;
                self
            }

            /// Use HTML parse mode.
            #[must_use]
            pub fn html(self) -> Self {
                self.parse_mode($crate::ParseMode::Html)
            }

            /// Use Markdown parse mode.
            #[must_use]
            pub fn markdown(self) -> Self {
                self.parse_mode($crate::ParseMode::Markdown)
            }

            /// Use MarkdownV2 parse mode (`markdownV2`).
            #[must_use]
            pub fn markdown_v2(self) -> Self {
                self.parse_mode($crate::ParseMode::MarkdownV2)
            }

            /// Send without any parse mode, ignoring the configured default (`normal`).
            #[must_use]
            pub fn normal(mut self) -> Self {
                self.parse_mode = None;
                self.plain = true;
                self
            }

            /// The parse mode set on this message, if any.
            #[must_use]
            pub fn get_parse_mode(&self) -> Option<$crate::ParseMode> {
                self.parse_mode
            }

            /// Whether [`normal`](Self::normal) turned the parse mode off.
            #[must_use]
            pub fn is_plain(&self) -> bool {
                self.plain
            }
        }
    };
}

pub(crate) use {parse_mode_options, shared_options};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_splits_into_rows() {
        assert_eq!(chunk(vec![1, 2, 3, 4, 5], 2), vec![vec![1, 2], vec![3, 4], vec![5]]);
        assert_eq!(chunk(vec![1, 2], 0), vec![vec![1], vec![2]]);
        assert!(chunk(Vec::<u8>::new(), 3).is_empty());
    }
}
