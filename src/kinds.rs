//! Location, venue, contact, poll and dice messages.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::message::ParseMode;
use crate::options::{SendOptions, shared_options};

/// Build a payload from the type's own fields and the shared options.
fn finish(mut payload: Map<String, Value>, options: &SendOptions) -> Value {
    options.apply(&mut payload);

    Value::Object(payload)
}

/// A point on the map, optionally live (`TelegramLocation`, `sendLocation`).
///
/// ```
/// use laravel_telegram::TelegramLocation;
///
/// let location = TelegramLocation::create(41.0082, 28.9784).live_period(600);
///
/// assert_eq!(location.payload()["live_period"], 600);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TelegramLocation {
    latitude: f64,
    longitude: f64,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    fields: Map<String, Value>,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramLocation);

impl TelegramLocation {
    /// A location at these coordinates.
    #[must_use]
    pub fn create(latitude: f64, longitude: f64) -> Self {
        Self {
            latitude,
            longitude,
            ..Self::default()
        }
    }

    /// Set the latitude.
    #[must_use]
    pub fn latitude(mut self, latitude: f64) -> Self {
        self.latitude = latitude;
        self
    }

    /// Set the longitude.
    #[must_use]
    pub fn longitude(mut self, longitude: f64) -> Self {
        self.longitude = longitude;
        self
    }

    /// The radius of uncertainty in meters, 0 to 1500 (`horizontalAccuracy`).
    #[must_use]
    pub fn horizontal_accuracy(mut self, meters: f64) -> Self {
        self.fields.insert("horizontal_accuracy".into(), json!(meters));
        self
    }

    /// For how many seconds the location can be updated (`livePeriod`).
    #[must_use]
    pub fn live_period(mut self, seconds: u32) -> Self {
        self.fields.insert("live_period".into(), json!(seconds));
        self
    }

    /// The direction the user moves in, 1 to 360 degrees.
    #[must_use]
    pub fn heading(mut self, degrees: u32) -> Self {
        self.fields.insert("heading".into(), json!(degrees));
        self
    }

    /// The distance for proximity alerts, in meters (`proximityAlertRadius`).
    #[must_use]
    pub fn proximity_alert_radius(mut self, meters: u32) -> Self {
        self.fields.insert("proximity_alert_radius".into(), json!(meters));
        self
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// The `sendLocation` payload without `chat_id`.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = self.fields.clone();
        payload.insert("latitude".into(), json!(self.latitude));
        payload.insert("longitude".into(), json!(self.longitude));

        finish(payload, &self.options)
    }
}

/// A named place (`TelegramVenue`, `sendVenue`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TelegramVenue {
    latitude: f64,
    longitude: f64,
    title: String,
    address: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    fields: Map<String, Value>,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramVenue);

impl TelegramVenue {
    /// A venue at these coordinates.
    #[must_use]
    pub fn create(latitude: f64, longitude: f64, title: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            latitude,
            longitude,
            title: title.into(),
            address: address.into(),
            ..Self::default()
        }
    }

    /// Set the latitude.
    #[must_use]
    pub fn latitude(mut self, latitude: f64) -> Self {
        self.latitude = latitude;
        self
    }

    /// Set the longitude.
    #[must_use]
    pub fn longitude(mut self, longitude: f64) -> Self {
        self.longitude = longitude;
        self
    }

    /// Set the venue's name.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Set the venue's address.
    #[must_use]
    pub fn address(mut self, address: impl Into<String>) -> Self {
        self.address = address.into();
        self
    }

    /// Foursquare identifier of the venue (`foursquareId`).
    #[must_use]
    pub fn foursquare_id(mut self, id: impl Into<String>) -> Self {
        self.fields.insert("foursquare_id".into(), Value::String(id.into()));
        self
    }

    /// Foursquare type of the venue (`foursquareType`).
    #[must_use]
    pub fn foursquare_type(mut self, kind: impl Into<String>) -> Self {
        self.fields.insert("foursquare_type".into(), Value::String(kind.into()));
        self
    }

    /// Google Places identifier of the venue (`googlePlaceId`).
    #[must_use]
    pub fn google_place_id(mut self, id: impl Into<String>) -> Self {
        self.fields.insert("google_place_id".into(), Value::String(id.into()));
        self
    }

    /// Google Places type of the venue (`googlePlaceType`).
    #[must_use]
    pub fn google_place_type(mut self, kind: impl Into<String>) -> Self {
        self.fields
            .insert("google_place_type".into(), Value::String(kind.into()));
        self
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// The `sendVenue` payload without `chat_id`.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = self.fields.clone();
        payload.insert("latitude".into(), json!(self.latitude));
        payload.insert("longitude".into(), json!(self.longitude));
        payload.insert("title".into(), Value::String(self.title.clone()));
        payload.insert("address".into(), Value::String(self.address.clone()));

        finish(payload, &self.options)
    }
}

/// A phone contact (`TelegramContact`, `sendContact`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramContact {
    phone_number: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    fields: Map<String, Value>,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramContact);

impl TelegramContact {
    /// A contact with this phone number.
    #[must_use]
    pub fn create(phone_number: impl Into<String>) -> Self {
        Self {
            phone_number: phone_number.into(),
            ..Self::default()
        }
    }

    /// Set the phone number (`phoneNumber`).
    #[must_use]
    pub fn phone_number(mut self, phone_number: impl Into<String>) -> Self {
        self.phone_number = phone_number.into();
        self
    }

    /// Set the first name (`firstName`), which Telegram requires.
    #[must_use]
    pub fn first_name(mut self, name: impl Into<String>) -> Self {
        self.fields.insert("first_name".into(), Value::String(name.into()));
        self
    }

    /// Set the last name (`lastName`).
    #[must_use]
    pub fn last_name(mut self, name: impl Into<String>) -> Self {
        self.fields.insert("last_name".into(), Value::String(name.into()));
        self
    }

    /// Attach a vCard (`vCard`).
    #[must_use]
    pub fn vcard(mut self, vcard: impl Into<String>) -> Self {
        self.fields.insert("vcard".into(), Value::String(vcard.into()));
        self
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// The `sendContact` payload without `chat_id`.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = self.fields.clone();
        payload.insert("phone_number".into(), Value::String(self.phone_number.clone()));

        finish(payload, &self.options)
    }
}

/// A poll or quiz (`TelegramPoll`, `sendPoll`).
///
/// ```
/// use laravel_telegram::TelegramPoll;
///
/// let poll = TelegramPoll::create("Lunch?").choices(["Pizza", "Sushi"]).quiz([1]);
///
/// assert_eq!(poll.payload()["type"], "quiz");
/// assert_eq!(poll.payload()["options"][0]["text"], "Pizza");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramPoll {
    question: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    fields: Map<String, Value>,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramPoll);

impl TelegramPoll {
    /// A poll with this question.
    #[must_use]
    pub fn create(question: impl Into<String>) -> Self {
        Self {
            question: question.into(),
            ..Self::default()
        }
    }

    fn field(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.fields.insert(key.into(), value.into());
        self
    }

    /// Set the question.
    #[must_use]
    pub fn question(mut self, question: impl Into<String>) -> Self {
        self.question = question.into();
        self
    }

    /// Set the answer options from plain texts (`choices`).
    #[must_use]
    pub fn choices<I, S>(self, choices: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let options: Vec<Value> = choices
            .into_iter()
            .map(|choice| json!({ "text": choice.into() }))
            .collect();

        self.field("options", options)
    }

    /// Set the answer options as `InputPollOption` objects, for example with media.
    #[must_use]
    pub fn choice_objects(self, choices: impl IntoIterator<Item = Value>) -> Self {
        self.field("options", choices.into_iter().collect::<Vec<_>>())
    }

    /// Set the poll description.
    #[must_use]
    pub fn description(self, description: impl Into<String>) -> Self {
        self.field("description", description.into())
    }

    /// Set the parse mode of the description (`descriptionParseMode`).
    #[must_use]
    pub fn description_parse_mode(self, mode: ParseMode) -> Self {
        self.field("description_parse_mode", mode.as_str())
    }

    /// Set explicit description entities (`descriptionEntities`).
    #[must_use]
    pub fn description_entities(self, entities: Value) -> Self {
        self.field("description_entities", entities)
    }

    /// Text shown for a wrong quiz answer (`explanation`).
    #[must_use]
    pub fn explanation(self, explanation: impl Into<String>) -> Self {
        self.field("explanation", explanation.into())
    }

    /// Set the parse mode of the explanation (`explanationParseMode`).
    #[must_use]
    pub fn explanation_parse_mode(self, mode: ParseMode) -> Self {
        self.field("explanation_parse_mode", mode.as_str())
    }

    /// Set explicit explanation entities (`explanationEntities`).
    #[must_use]
    pub fn explanation_entities(self, entities: Value) -> Self {
        self.field("explanation_entities", entities)
    }

    /// Set the poll type, `regular` or `quiz` (`type`).
    #[must_use]
    pub fn kind(self, kind: impl Into<String>) -> Self {
        self.field("type", kind.into())
    }

    /// Turn the poll into a quiz with these zero-based correct options (`quiz`).
    #[must_use]
    pub fn quiz(self, correct_option_ids: impl IntoIterator<Item = u32>) -> Self {
        let ids: Vec<u32> = correct_option_ids.into_iter().collect();

        self.kind("quiz").field("correct_option_ids", ids)
    }

    /// Let voters change their vote (`allowsRevoting`).
    #[must_use]
    pub fn allows_revoting(self, allow: bool) -> Self {
        self.field("allows_revoting", allow)
    }

    /// Shuffle the options for each voter (`shuffleOptions`).
    #[must_use]
    pub fn shuffle_options(self, shuffle: bool) -> Self {
        self.field("shuffle_options", shuffle)
    }

    /// Let voters add options (`allowAddingOptions`).
    #[must_use]
    pub fn allow_adding_options(self, allow: bool) -> Self {
        self.field("allow_adding_options", allow)
    }

    /// Hide the results until the poll closes (`hideResultsUntilCloses`).
    #[must_use]
    pub fn hide_results_until_closes(self, hide: bool) -> Self {
        self.field("hide_results_until_closes", hide)
    }

    /// Only chat members can vote (`membersOnly`).
    #[must_use]
    pub fn members_only(self, members_only: bool) -> Self {
        self.field("members_only", members_only)
    }

    /// Only users from these two-letter country codes can vote (`countryCodes`).
    #[must_use]
    pub fn country_codes<I, S>(self, codes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let codes: Vec<String> = codes.into_iter().map(Into::into).collect();

        self.field("country_codes", codes)
    }

    /// Make the poll anonymous or not (`isAnonymous`).
    #[must_use]
    pub fn is_anonymous(self, anonymous: bool) -> Self {
        self.field("is_anonymous", anonymous)
    }

    /// Allow several answers (`allowsMultipleAnswers`).
    #[must_use]
    pub fn allows_multiple_answers(self, allow: bool) -> Self {
        self.field("allows_multiple_answers", allow)
    }

    /// Close the poll this many seconds after it is sent (`openPeriod`).
    #[must_use]
    pub fn open_period(self, seconds: u32) -> Self {
        self.field("open_period", seconds)
    }

    /// Close the poll at this Unix time (`closeDate`).
    #[must_use]
    pub fn close_date(self, timestamp: i64) -> Self {
        self.field("close_date", timestamp)
    }

    /// Media shown with the question, an `InputPollMedia` object (`media`).
    #[must_use]
    pub fn media(self, media: Value) -> Self {
        self.field("media", media)
    }

    /// Media shown with the quiz explanation (`explanationMedia`).
    #[must_use]
    pub fn explanation_media(self, media: Value) -> Self {
        self.field("explanation_media", media)
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// The `sendPoll` payload without `chat_id`.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = self.fields.clone();
        payload.insert("question".into(), Value::String(self.question.clone()));

        finish(payload, &self.options)
    }
}

/// An animated emoji with a random value (`TelegramDice`, `sendDice`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramDice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emoji: Option<String>,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramDice);

impl TelegramDice {
    /// A dice with Telegram's default emoji (a die).
    #[must_use]
    pub fn create() -> Self {
        Self::default()
    }

    /// Use another emoji: a die, darts, basketball, football, bowling or slot machine.
    #[must_use]
    pub fn emoji(mut self, emoji: impl Into<String>) -> Self {
        let emoji = emoji.into();
        self.emoji = (!emoji.is_empty()).then_some(emoji);
        self
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// The `sendDice` payload without `chat_id`.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = Map::new();

        if let Some(emoji) = &self.emoji {
            payload.insert("emoji".into(), Value::String(emoji.clone()));
        }

        finish(payload, &self.options)
    }
}
