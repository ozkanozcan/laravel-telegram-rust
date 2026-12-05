//! `TelegramContent`: any message the notification channel and `TelegramBot::send` can send.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::bot::BotConfig;
use crate::error::{ApiError, Result};
use crate::kinds::{TelegramContact, TelegramDice, TelegramLocation, TelegramPoll, TelegramVenue};
use crate::media::{TelegramFile, TelegramMediaGroup, Upload};
use crate::message::{ChatId, MAX_MESSAGE_LENGTH, TelegramMessage};
use crate::options::SendOptions;
use crate::rich::{TelegramRichMessage, TelegramRichMessageDraft};

/// Any outgoing message: the message of the `telegram` notification channel (`TelegramSenderContract`).
///
/// Every message type converts into it, so a notification's `#[via(Telegram)]` method may return
/// a [`TelegramMessage`], a [`TelegramFile`], a [`TelegramPoll`] and so on.
///
/// It serializes with a `kind` tag. A plain [`TelegramMessage`] (the form queued by 0.1) still
/// deserializes, as a [`TelegramContent::Message`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum TelegramContent {
    /// A text message (`sendMessage`).
    Message(TelegramMessage),
    /// A photo, document, audio, video, animation, voice, video note, sticker or live photo.
    File(TelegramFile),
    /// An album (`sendMediaGroup`).
    MediaGroup(TelegramMediaGroup),
    /// A location (`sendLocation`).
    Location(TelegramLocation),
    /// A venue (`sendVenue`).
    Venue(TelegramVenue),
    /// A contact (`sendContact`).
    Contact(TelegramContact),
    /// A poll or quiz (`sendPoll`).
    Poll(TelegramPoll),
    /// A dice (`sendDice`).
    Dice(TelegramDice),
    /// A rich message (`sendRichMessage`).
    RichMessage(TelegramRichMessage),
    /// A rich message draft (`sendRichMessageDraft`).
    RichMessageDraft(TelegramRichMessageDraft),
}

/// A prepared request: the method, its parameters without `chat_id`, and the uploads.
#[derive(Debug)]
pub(crate) struct Prepared {
    pub(crate) method: &'static str,
    pub(crate) params: Map<String, Value>,
    pub(crate) uploads: Vec<Upload>,
}

impl TelegramContent {
    pub(crate) fn send_options(&self) -> &SendOptions {
        match self {
            Self::Message(message) => message.send_options(),
            Self::File(file) => file.send_options(),
            Self::MediaGroup(group) => group.send_options(),
            Self::Location(location) => location.send_options(),
            Self::Venue(venue) => venue.send_options(),
            Self::Contact(contact) => contact.send_options(),
            Self::Poll(poll) => poll.send_options(),
            Self::Dice(dice) => dice.send_options(),
            Self::RichMessage(message) => message.send_options(),
            Self::RichMessageDraft(draft) => draft.send_options(),
        }
    }

    /// The Bot API method that sends it, for example `sendPoll`.
    #[must_use]
    pub fn method(&self) -> &'static str {
        match self {
            Self::Message(_) => "sendMessage",
            Self::File(file) => file.file_type().method(),
            Self::MediaGroup(_) => "sendMediaGroup",
            Self::Location(_) => "sendLocation",
            Self::Venue(_) => "sendVenue",
            Self::Contact(_) => "sendContact",
            Self::Poll(_) => "sendPoll",
            Self::Dice(_) => "sendDice",
            Self::RichMessage(_) => "sendRichMessage",
            Self::RichMessageDraft(_) => "sendRichMessageDraft",
        }
    }

    /// The payload without `chat_id` and configured defaults (`toArray`).
    #[must_use]
    pub fn payload(&self) -> Value {
        match self {
            Self::Message(message) => message.payload(),
            Self::File(file) => file.payload(),
            Self::MediaGroup(group) => group.payload(),
            Self::Location(location) => location.payload(),
            Self::Venue(venue) => venue.payload(),
            Self::Contact(contact) => contact.payload(),
            Self::Poll(poll) => poll.payload(),
            Self::Dice(dice) => dice.payload(),
            Self::RichMessage(message) => message.payload(),
            Self::RichMessageDraft(draft) => draft.payload(),
        }
    }

    /// The text of a text message, or the caption of a file.
    #[must_use]
    pub fn get_text(&self) -> Option<&str> {
        match self {
            Self::Message(message) => message.get_text(),
            Self::File(file) => file.get_caption(),
            _ => None,
        }
    }

    /// The recipient chat override, if any.
    #[must_use]
    pub fn get_chat_id(&self) -> Option<&ChatId> {
        self.send_options().chat_id.as_ref()
    }

    /// The bot name override, if any.
    #[must_use]
    pub fn get_bot(&self) -> Option<&str> {
        self.send_options().bot.as_deref()
    }

    /// The bot token override, if any.
    #[must_use]
    pub fn get_token(&self) -> Option<&str> {
        self.send_options().token.as_deref()
    }

    /// Whether the message passes its `send_when` condition (`canSend`).
    #[must_use]
    pub fn can_send(&self) -> bool {
        self.send_options().can_send()
    }

    /// The text message, when it is one.
    #[must_use]
    pub fn as_message(&self) -> Option<&TelegramMessage> {
        match self {
            Self::Message(message) => Some(message),
            _ => None,
        }
    }

    /// The text message's inline keyboard rows, or the shared keyboard of any other kind.
    #[must_use]
    pub fn get_inline_keyboard(&self) -> &[Vec<crate::InlineButton>] {
        &self.send_options().inline_keyboard
    }

    /// Check what Telegram would refuse, before anything is sent: a text message without text,
    /// or over 4,096 characters without [`chunk`](TelegramMessage::chunk); a file without a file.
    ///
    /// # Errors
    ///
    /// A message describing the problem.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Self::Message(message) => {
                let text = message.get_text().unwrap_or_default();

                if text.is_empty() {
                    return Err("a Telegram message needs text".to_owned());
                }

                if !message.should_chunk() && text.chars().count() > MAX_MESSAGE_LENGTH {
                    return Err("a Telegram message holds at most 4,096 characters".to_owned());
                }

                Ok(())
            }
            Self::File(file) if file.get_file().is_none() => Err("a Telegram file needs a file".to_owned()),
            Self::MediaGroup(group) if group.is_empty() => Err("a Telegram media group needs media".to_owned()),
            _ => Ok(()),
        }
    }

    /// Build the request for `chat_id` with the configured defaults: the parse mode for text and
    /// captions, link previews for text, silent delivery for every kind but drafts.
    pub(crate) fn prepare(&self, config: &BotConfig) -> Result<Prepared> {
        let (params, uploads) = match self {
            Self::Message(message) => {
                let mut params = object(message.payload());

                if !params.contains_key("parse_mode")
                    && !message.is_plain()
                    && let Some(mode) = config.parse_mode
                {
                    params.insert("parse_mode".into(), json!(mode));
                }

                if message.disable_web_page_preview().is_none() && config.disable_web_page_preview {
                    params.insert("disable_web_page_preview".into(), Value::Bool(true));
                }

                (params, Vec::new())
            }
            Self::File(file) => {
                let (mut params, uploads) = file.request()?;

                if params.contains_key("caption")
                    && !params.contains_key("parse_mode")
                    && !file.is_plain()
                    && let Some(mode) = config.parse_mode
                {
                    params.insert("parse_mode".into(), json!(mode));
                }

                (params, uploads)
            }
            Self::MediaGroup(group) => {
                let mode = if group.is_plain() {
                    None
                } else {
                    group.get_parse_mode().or(config.parse_mode)
                };

                group.request(mode)?
            }
            Self::RichMessage(message) => {
                message.validate()?;

                (object(message.payload()), Vec::new())
            }
            Self::RichMessageDraft(draft) => {
                draft.validate()?;

                return Ok(Prepared {
                    method: self.method(),
                    params: object(draft.payload()),
                    uploads: Vec::new(),
                });
            }
            other => (object(other.payload()), Vec::new()),
        };

        let mut params = params;

        if !params.contains_key("disable_notification") && config.disable_notification {
            params.insert("disable_notification".into(), Value::Bool(true));
        }

        Ok(Prepared {
            method: self.method(),
            params,
            uploads,
        })
    }
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

impl PartialEq<TelegramMessage> for TelegramContent {
    fn eq(&self, other: &TelegramMessage) -> bool {
        self.as_message() == Some(other)
    }
}

/// The tagged form used to serialize [`TelegramContent`].
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
enum Tagged {
    Message(TelegramMessage),
    File(TelegramFile),
    MediaGroup(TelegramMediaGroup),
    Location(TelegramLocation),
    Venue(TelegramVenue),
    Contact(TelegramContact),
    Poll(TelegramPoll),
    Dice(TelegramDice),
    RichMessage(TelegramRichMessage),
    RichMessageDraft(TelegramRichMessageDraft),
}

impl Serialize for TelegramContent {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let tagged = match self.clone() {
            Self::Message(message) => Tagged::Message(message),
            Self::File(file) => Tagged::File(file),
            Self::MediaGroup(group) => Tagged::MediaGroup(group),
            Self::Location(location) => Tagged::Location(location),
            Self::Venue(venue) => Tagged::Venue(venue),
            Self::Contact(contact) => Tagged::Contact(contact),
            Self::Poll(poll) => Tagged::Poll(poll),
            Self::Dice(dice) => Tagged::Dice(dice),
            Self::RichMessage(message) => Tagged::RichMessage(message),
            Self::RichMessageDraft(draft) => Tagged::RichMessageDraft(draft),
        };

        tagged.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for TelegramContent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let tagged = value.get("kind").is_some_and(Value::is_string) && value.get("data").is_some();

        if !tagged {
            return serde_json::from_value(value)
                .map(Self::Message)
                .map_err(serde::de::Error::custom);
        }

        let tagged: Tagged = serde_json::from_value(value).map_err(serde::de::Error::custom)?;

        Ok(match tagged {
            Tagged::Message(message) => Self::Message(message),
            Tagged::File(file) => Self::File(file),
            Tagged::MediaGroup(group) => Self::MediaGroup(group),
            Tagged::Location(location) => Self::Location(location),
            Tagged::Venue(venue) => Self::Venue(venue),
            Tagged::Contact(contact) => Self::Contact(contact),
            Tagged::Poll(poll) => Self::Poll(poll),
            Tagged::Dice(dice) => Self::Dice(dice),
            Tagged::RichMessage(message) => Self::RichMessage(message),
            Tagged::RichMessageDraft(draft) => Self::RichMessageDraft(draft),
        })
    }
}

macro_rules! content_from {
    ($($variant:ident($type:ty)),* $(,)?) => {
        $(
            impl From<$type> for TelegramContent {
                fn from(message: $type) -> Self {
                    Self::$variant(message)
                }
            }
        )*
    };
}

content_from!(
    Message(TelegramMessage),
    File(TelegramFile),
    MediaGroup(TelegramMediaGroup),
    Location(TelegramLocation),
    Venue(TelegramVenue),
    Contact(TelegramContact),
    Poll(TelegramPoll),
    Dice(TelegramDice),
    RichMessage(TelegramRichMessage),
    RichMessageDraft(TelegramRichMessageDraft),
);

impl From<&str> for TelegramContent {
    fn from(text: &str) -> Self {
        Self::Message(TelegramMessage::create(text))
    }
}

impl From<String> for TelegramContent {
    fn from(text: String) -> Self {
        Self::Message(TelegramMessage::create(text))
    }
}

/// A local refusal, reported the way Telegram reports a bad request.
pub(crate) fn bad_request(description: impl Into<String>) -> crate::Error {
    ApiError::new(description, 400).into()
}
