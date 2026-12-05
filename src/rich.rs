//! Rich messages (Bot API 10.1 `sendRichMessage`) and streamed drafts (`sendRichMessageDraft`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::{ApiError, Result};
use crate::options::{SendOptions, shared_options};

/// Rich text: a plain string or a `RichText` object or array, as the Bot API accepts it.
pub type RichText = Value;

/// A long-form message built from blocks or from one Markdown or HTML document
/// (`TelegramRichMessage`).
///
/// Builders that take [`RichText`] accept anything that converts into JSON, so a plain `&str`
/// works. Block types without a builder, such as `collage` and `slideshow`, go through
/// [`block`](Self::block).
///
/// ```
/// use laravel_telegram::TelegramRichMessage;
///
/// let post = TelegramRichMessage::create()
///     .heading("Invoice #1234 paid", 1)
///     .paragraph("Thanks for your payment.")
///     .divider()
///     .footer("Questions? Reply to this message.");
///
/// assert_eq!(post.get_rich_message()["blocks"][0]["type"], "heading");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramRichMessage {
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    rich_message: Map<String, Value>,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramRichMessage);

impl TelegramRichMessage {
    /// An empty rich message.
    #[must_use]
    pub fn create() -> Self {
        Self::default()
    }

    /// Set the Markdown content. Attached media are referenced with `tg://photo?id=` style links.
    #[must_use]
    pub fn markdown(mut self, markdown: impl Into<String>) -> Self {
        self.rich_message
            .insert("markdown".into(), Value::String(markdown.into()));
        self
    }

    /// Set the HTML content.
    #[must_use]
    pub fn html(mut self, html: impl Into<String>) -> Self {
        self.rich_message.insert("html".into(), Value::String(html.into()));
        self
    }

    /// Render right-to-left (`rtl`).
    #[must_use]
    pub fn rtl(mut self, rtl: bool) -> Self {
        self.rich_message.insert("is_rtl".into(), Value::Bool(rtl));
        self
    }

    /// Do not detect links, mentions and other entities automatically (`skipEntityDetection`).
    #[must_use]
    pub fn skip_entity_detection(mut self, skip: bool) -> Self {
        self.rich_message
            .insert("skip_entity_detection".into(), Value::Bool(skip));
        self
    }

    /// Attach a media item the content refers to by `id`: 1 to 64 characters of `A-Z`, `a-z`,
    /// `0-9`, `_` and `-`. `media` is an `InputMedia*` object; uploads are not supported, use a URL
    /// or `file_id`. An invalid id fails the send with a `400` [`ApiError`].
    #[must_use]
    pub fn media(mut self, id: impl Into<String>, media: Value) -> Self {
        let items = self
            .rich_message
            .entry("media")
            .or_insert_with(|| Value::Array(Vec::new()));

        if let Value::Array(items) = items {
            items.push(json!({ "id": id.into(), "media": media }));
        }

        self
    }

    /// Add a raw `InputRichBlock` (`block`).
    #[must_use]
    pub fn block(mut self, block: Value) -> Self {
        let blocks = self
            .rich_message
            .entry("blocks")
            .or_insert_with(|| Value::Array(Vec::new()));

        if let Value::Array(blocks) = blocks {
            blocks.push(block);
        }

        self
    }

    /// Add a paragraph.
    #[must_use]
    pub fn paragraph(self, text: impl Into<RichText>) -> Self {
        self.block(json!({ "type": "paragraph", "text": text.into() }))
    }

    /// Add a heading of size 1 to 6.
    #[must_use]
    pub fn heading(self, text: impl Into<RichText>, size: u8) -> Self {
        self.block(json!({ "type": "heading", "text": text.into(), "size": size }))
    }

    /// Add a preformatted block, optionally with a language for highlighting.
    #[must_use]
    pub fn preformatted(self, text: impl Into<RichText>, language: Option<&str>) -> Self {
        let mut block = json!({ "type": "pre", "text": text.into() });

        if let Some(language) = language {
            block["language"] = json!(language);
        }

        self.block(block)
    }

    /// Add a footer.
    #[must_use]
    pub fn footer(self, text: impl Into<RichText>) -> Self {
        self.block(json!({ "type": "footer", "text": text.into() }))
    }

    /// Add a divider.
    #[must_use]
    pub fn divider(self) -> Self {
        self.block(json!({ "type": "divider" }))
    }

    /// Add a mathematical expression (`math`).
    #[must_use]
    pub fn math(self, expression: impl Into<String>) -> Self {
        self.block(json!({ "type": "mathematical_expression", "expression": expression.into() }))
    }

    /// Add an anchor that links can point to.
    #[must_use]
    pub fn anchor(self, name: impl Into<String>) -> Self {
        self.block(json!({ "type": "anchor", "name": name.into() }))
    }

    /// Add a blockquote. A string becomes one paragraph; an array is used as the blocks.
    #[must_use]
    pub fn blockquote(self, blocks: impl Into<Value>, credit: Option<RichText>) -> Self {
        let blocks = match blocks.into() {
            Value::String(text) => json!([{ "type": "paragraph", "text": text }]),
            other => other,
        };

        self.block(with_credit(json!({ "type": "blockquote", "blocks": blocks }), credit))
    }

    /// Add a blockquote that can be collapsed (`expandableBlockquote`).
    #[must_use]
    pub fn expandable_blockquote(self, text: impl Into<RichText>, credit: Option<RichText>) -> Self {
        self.block(with_credit(
            json!({ "type": "expandable_blockquote", "text": text.into() }),
            credit,
        ))
    }

    /// Add a pull quote.
    #[must_use]
    pub fn pullquote(self, text: impl Into<RichText>, credit: Option<RichText>) -> Self {
        self.block(with_credit(json!({ "type": "pullquote", "text": text.into() }), credit))
    }

    /// Add a collapsible block with a summary.
    #[must_use]
    pub fn details(self, summary: impl Into<RichText>, blocks: Value, is_open: bool) -> Self {
        self.block(json!({
            "type": "details",
            "summary": summary.into(),
            "blocks": blocks,
            "is_open": is_open,
        }))
    }

    /// Add a table of `RichBlockTableCell` rows.
    #[must_use]
    pub fn table(self, cells: Value, bordered: bool, striped: bool, caption: Option<RichText>, compact: bool) -> Self {
        let mut block = json!({
            "type": "table",
            "cells": cells,
            "is_bordered": bordered,
            "is_striped": striped,
            "is_compact": compact,
        });

        if let Some(caption) = caption {
            block["caption"] = caption;
        }

        self.block(block)
    }

    /// Add a list. A string item becomes one paragraph; an object is used as the list item
    /// (`listBlock`).
    #[must_use]
    pub fn list_block(self, items: impl IntoIterator<Item = Value>) -> Self {
        let items: Vec<Value> = items
            .into_iter()
            .map(|item| match item {
                Value::String(text) => json!({ "blocks": [{ "type": "paragraph", "text": text }] }),
                other => other,
            })
            .collect();

        self.block(json!({ "type": "list", "items": items }))
    }

    /// Add a row of 1 to 8 `RichMessageButton` objects, aligned `left`, `center` or `right`.
    #[must_use]
    pub fn buttons(self, buttons: impl IntoIterator<Item = Value>, align: Option<&str>) -> Self {
        let mut block = json!({ "type": "buttons", "buttons": buttons.into_iter().collect::<Vec<_>>() });

        if let Some(align) = align {
            block["align"] = json!(align);
        }

        self.block(block)
    }

    /// Add a thinking block.
    #[must_use]
    pub fn thinking(self, text: impl Into<RichText>) -> Self {
        self.block(json!({ "type": "thinking", "text": text.into() }))
    }

    /// Add a map.
    #[must_use]
    pub fn map(self, latitude: f64, longitude: f64, zoom: u32, width: u32, height: u32) -> Self {
        self.block(json!({
            "type": "map",
            "location": { "latitude": latitude, "longitude": longitude },
            "zoom": zoom,
            "width": width,
            "height": height,
        }))
    }

    /// Add a photo block from an `InputMediaPhoto` object and an optional `RichBlockCaption`.
    #[must_use]
    pub fn photo_block(self, photo: Value, caption: Option<Value>) -> Self {
        self.media_block("photo", photo, caption)
    }

    /// Add a video block.
    #[must_use]
    pub fn video_block(self, video: Value, caption: Option<Value>) -> Self {
        self.media_block("video", video, caption)
    }

    /// Add an audio block.
    #[must_use]
    pub fn audio_block(self, audio: Value, caption: Option<Value>) -> Self {
        self.media_block("audio", audio, caption)
    }

    /// Add a document block.
    #[must_use]
    pub fn document_block(self, document: Value, caption: Option<Value>) -> Self {
        self.media_block("document", document, caption)
    }

    /// Add an animation block.
    #[must_use]
    pub fn animation_block(self, animation: Value, caption: Option<Value>) -> Self {
        self.media_block("animation", animation, caption)
    }

    /// Add a voice note block.
    #[must_use]
    pub fn voice_note_block(self, voice_note: Value, caption: Option<Value>) -> Self {
        self.media_block("voice_note", voice_note, caption)
    }

    fn media_block(self, kind: &str, media: Value, caption: Option<Value>) -> Self {
        let mut block = json!({ "type": kind, kind: media });

        if let Some(caption) = caption {
            block["caption"] = caption;
        }

        self.block(block)
    }

    /// The `InputRichMessage` built so far (`getRichMessage`).
    #[must_use]
    pub fn get_rich_message(&self) -> Value {
        Value::Object(self.rich_message.clone())
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// Check the media identifiers.
    pub(crate) fn validate(&self) -> Result<()> {
        let ids = self
            .rich_message
            .get("media")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.get("id").and_then(Value::as_str));

        for id in ids {
            let valid = (1..=64).contains(&id.len())
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');

            if !valid {
                return Err(ApiError::new(
                    format!(
                        "Invalid rich message media identifier: {id}. It must be 1-64 characters long and contain only letters, digits, underscores and hyphens."
                    ),
                    400,
                )
                .into());
            }
        }

        Ok(())
    }

    /// The `sendRichMessage` payload without `chat_id`.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = Map::new();
        payload.insert("rich_message".into(), self.get_rich_message());
        self.options.apply(&mut payload);

        Value::Object(payload)
    }
}

fn with_credit(mut block: Value, credit: Option<RichText>) -> Value {
    if let Some(credit) = credit {
        block["credit"] = credit;
    }

    block
}

/// The parameters `sendRichMessageDraft` accepts.
pub(crate) const DRAFT_PARAMS: [&str; 6] = [
    "chat_id",
    "message_thread_id",
    "draft_id",
    "rich_message",
    "can_stop",
    "keep_on_stop",
];

/// A temporary rich message shown while it is being written, for example a streamed AI answer
/// (`TelegramRichMessageDraft`).
///
/// Send it again with the same [`draft_id`](Self::draft_id) to replace the content, then
/// [`finalize`](crate::TelegramBot::finalize_draft) it into a permanent message. Drafts work in
/// private chats only. Every builder of [`TelegramRichMessage`] is reachable through
/// [`rich`](Self::rich).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramRichMessageDraft {
    message: TelegramRichMessage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    can_stop: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keep_on_stop: Option<bool>,
}

impl TelegramRichMessageDraft {
    /// An empty draft.
    #[must_use]
    pub fn create() -> Self {
        Self::default()
    }

    /// Change the content with any [`TelegramRichMessage`] builder.
    #[must_use]
    pub fn rich(mut self, build: impl FnOnce(TelegramRichMessage) -> TelegramRichMessage) -> Self {
        self.message = build(self.message);
        self
    }

    /// Set the Markdown content.
    #[must_use]
    pub fn markdown(self, markdown: impl Into<String>) -> Self {
        self.rich(|message| message.markdown(markdown))
    }

    /// Set the HTML content.
    #[must_use]
    pub fn html(self, html: impl Into<String>) -> Self {
        self.rich(|message| message.html(html))
    }

    /// Set the recipient chat.
    #[must_use]
    pub fn to(self, chat_id: impl Into<crate::ChatId>) -> Self {
        self.rich(|message| message.to(chat_id))
    }

    /// Set the draft identifier, any non-zero integer that stays the same for one stream
    /// (`draftId`). Zero fails the send with a `400` [`ApiError`].
    #[must_use]
    pub fn draft_id(mut self, draft_id: i64) -> Self {
        self.draft_id = Some(draft_id);
        self
    }

    /// Show a button that stops the generation (`canStop`).
    #[must_use]
    pub fn can_stop(mut self, can_stop: bool) -> Self {
        self.can_stop = Some(can_stop);
        self
    }

    /// Keep the partial draft when it is stopped (`keepOnStop`).
    #[must_use]
    pub fn keep_on_stop(mut self, keep: bool) -> Self {
        self.keep_on_stop = Some(keep);
        self
    }

    /// The rich message the draft becomes when it is finalized.
    #[must_use]
    pub fn message(&self) -> &TelegramRichMessage {
        &self.message
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        self.message.send_options()
    }

    pub(crate) fn validate(&self) -> Result<()> {
        match self.draft_id {
            None => Err(ApiError::new(
                "You must provide a draft identifier with `draft_id()` to send a rich message draft.",
                400,
            )
            .into()),
            Some(0) => Err(ApiError::new(
                "Invalid rich message draft identifier: 0. It must be a non-zero integer.",
                400,
            )
            .into()),
            Some(_) => self.message.validate(),
        }
    }

    /// The `sendRichMessageDraft` payload without `chat_id`: only the parameters the method
    /// accepts.
    #[must_use]
    pub fn payload(&self) -> Value {
        let Value::Object(mut payload) = self.message.payload() else {
            unreachable!("the payload is an object")
        };

        if let Some(draft_id) = self.draft_id {
            payload.insert("draft_id".into(), json!(draft_id));
        }

        if let Some(can_stop) = self.can_stop {
            payload.insert("can_stop".into(), Value::Bool(can_stop));
        }

        if let Some(keep) = self.keep_on_stop {
            payload.insert("keep_on_stop".into(), Value::Bool(keep));
        }

        payload.retain(|key, _| DRAFT_PARAMS.contains(&key.as_str()));

        Value::Object(payload)
    }
}
