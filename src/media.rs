//! Files and media groups: `TelegramFile`, `TelegramMediaGroup`, `FileType` and `InputFile`.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{ApiError, Result};
use crate::message::ParseMode;
use crate::options::{SendOptions, parse_mode_options, shared_options};

/// The kind of file a [`TelegramFile`] sends; it picks the Bot API method (`FileType`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileType {
    /// `sendDocument`
    #[default]
    Document,
    /// `sendPhoto`
    Photo,
    /// `sendAudio`
    Audio,
    /// `sendVideo`
    Video,
    /// `sendAnimation` (GIF or soundless video)
    Animation,
    /// `sendVoice`
    Voice,
    /// `sendVideoNote` (round video, no caption)
    VideoNote,
    /// `sendSticker` (no caption)
    Sticker,
    /// `sendLivePhoto`
    LivePhoto,
}

impl FileType {
    /// Every file type.
    pub const ALL: [Self; 9] = [
        Self::Document,
        Self::Photo,
        Self::Audio,
        Self::Video,
        Self::Animation,
        Self::Voice,
        Self::VideoNote,
        Self::Sticker,
        Self::LivePhoto,
    ];

    /// The Bot API field name, for example `video_note`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Photo => "photo",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Animation => "animation",
            Self::Voice => "voice",
            Self::VideoNote => "video_note",
            Self::Sticker => "sticker",
            Self::LivePhoto => "live_photo",
        }
    }

    /// The Bot API method, for example `sendVideoNote`.
    #[must_use]
    pub fn method(self) -> &'static str {
        match self {
            Self::Document => "sendDocument",
            Self::Photo => "sendPhoto",
            Self::Audio => "sendAudio",
            Self::Video => "sendVideo",
            Self::Animation => "sendAnimation",
            Self::Voice => "sendVoice",
            Self::VideoNote => "sendVideoNote",
            Self::Sticker => "sendSticker",
            Self::LivePhoto => "sendLivePhoto",
        }
    }

    /// Whether Telegram accepts a caption for this type (not for video notes and stickers).
    #[must_use]
    pub fn supports_caption(self) -> bool {
        !matches!(self, Self::VideoNote | Self::Sticker)
    }
}

impl fmt::Display for FileType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for FileType {
    type Err = ApiError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .ok_or_else(|| {
                let supported: Vec<&str> = Self::ALL.iter().map(|kind| kind.as_str()).collect();

                ApiError::new(
                    format!("Invalid file type: {value}. Supported types: {}.", supported.join(", ")),
                    400,
                )
            })
    }
}

/// A file to send: a URL or `file_id` Telegram fetches itself, or a local file or bytes that are
/// uploaded with `multipart/form-data`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum InputFile {
    /// A URL or an existing `file_id`.
    Remote {
        /// The URL or `file_id`.
        value: String,
    },
    /// A local file, read when the message is sent.
    Path {
        /// The file's path.
        path: PathBuf,
        /// The file name sent to Telegram; the path's file name when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
    },
    /// File contents held in memory. Queued messages store them, so prefer a path or URL for
    /// large queued files.
    Bytes {
        /// The contents.
        data: Vec<u8>,
        /// The file name sent to Telegram.
        filename: String,
    },
}

impl fmt::Debug for InputFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Remote { value } => f.debug_tuple("Remote").field(value).finish(),
            Self::Path { path, filename } => f
                .debug_struct("Path")
                .field("path", path)
                .field("filename", filename)
                .finish(),
            Self::Bytes { data, filename } => f
                .debug_struct("Bytes")
                .field("len", &data.len())
                .field("filename", filename)
                .finish(),
        }
    }
}

impl InputFile {
    /// Decide like the PHP package: an existing local file is uploaded, anything else is sent as
    /// a URL or `file_id`.
    #[must_use]
    pub fn auto(value: impl Into<String>) -> Self {
        let value = value.into();

        if Path::new(&value).is_file() {
            Self::Path {
                path: PathBuf::from(value),
                filename: None,
            }
        } else {
            Self::Remote { value }
        }
    }

    /// A URL or `file_id` that Telegram fetches itself.
    #[must_use]
    pub fn remote(value: impl Into<String>) -> Self {
        Self::Remote { value: value.into() }
    }

    /// A local file to upload.
    #[must_use]
    pub fn path(path: impl Into<PathBuf>) -> Self {
        Self::Path {
            path: path.into(),
            filename: None,
        }
    }

    /// File contents to upload under the given file name.
    #[must_use]
    pub fn bytes(data: impl Into<Vec<u8>>, filename: impl Into<String>) -> Self {
        Self::Bytes {
            data: data.into(),
            filename: filename.into(),
        }
    }

    /// Send the upload under this file name.
    #[must_use]
    pub fn filename(self, name: impl Into<String>) -> Self {
        match self {
            Self::Path { path, .. } => Self::Path {
                path,
                filename: Some(name.into()),
            },
            Self::Bytes { data, .. } => Self::Bytes {
                data,
                filename: name.into(),
            },
            remote @ Self::Remote { .. } => remote,
        }
    }

    /// Whether the file is uploaded (a path or bytes) rather than fetched by Telegram.
    #[must_use]
    pub fn is_upload(&self) -> bool {
        !matches!(self, Self::Remote { .. })
    }

    /// Check a remote value: a URL or a `file_id` (`A-Z`, `a-z`, `0-9`, `_` and `-`).
    pub(crate) fn validate(&self) -> Result<()> {
        if let Self::Remote { value } = self
            && !is_url(value)
            && !is_file_id(value)
        {
            return Err(invalid_file(value).into());
        }

        Ok(())
    }

    /// Read the file to upload: its bytes and file name.
    pub(crate) async fn read(&self) -> Result<(Vec<u8>, String)> {
        match self {
            Self::Remote { value } => Err(invalid_file(value).into()),
            Self::Bytes { data, filename } => Ok((data.clone(), filename.clone())),
            Self::Path { path, filename } => {
                let data = tokio::fs::read(path)
                    .await
                    .map_err(|_| ApiError::new(format!("Failed to open file: {}", path.display()), 400))?;
                let name = filename.clone().unwrap_or_else(|| {
                    path.file_name()
                        .map_or_else(|| "file".to_owned(), |name| name.to_string_lossy().into_owned())
                });

                Ok((data, name))
            }
        }
    }
}

impl From<&str> for InputFile {
    fn from(value: &str) -> Self {
        Self::auto(value)
    }
}

impl From<String> for InputFile {
    fn from(value: String) -> Self {
        Self::auto(value)
    }
}

impl From<PathBuf> for InputFile {
    fn from(path: PathBuf) -> Self {
        Self::path(path)
    }
}

impl From<&Path> for InputFile {
    fn from(path: &Path) -> Self {
        Self::path(path)
    }
}

fn invalid_file(value: &str) -> ApiError {
    ApiError::new(format!("Invalid file identifier: {value}"), 400)
}

fn is_url(value: &str) -> bool {
    value.split_once("://").is_some_and(|(scheme, rest)| {
        !scheme.is_empty() && scheme.bytes().all(|b| b.is_ascii_alphabetic()) && !rest.is_empty()
    })
}

fn is_file_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// A file upload of a request: the multipart field name and the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Upload {
    pub(crate) name: String,
    pub(crate) file: InputFile,
}

/// A photo, document, audio, video, animation, voice message, video note, sticker or live photo
/// (`TelegramFile`).
///
/// ```
/// use laravel_telegram::TelegramFile;
///
/// let file = TelegramFile::create("Your invoice")
///     .document("https://example.com/invoice.pdf")
///     .button("Open", "https://example.com/invoices/7");
///
/// assert_eq!(file.payload()["document"], "https://example.com/invoice.pdf");
/// assert_eq!(file.payload()["caption"], "Your invoice");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramFile {
    #[serde(default)]
    kind: FileType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<InputFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parse_mode: Option<ParseMode>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    plain: bool,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramFile);
parse_mode_options!(TelegramFile);

impl TelegramFile {
    /// An empty file message.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A file message with this caption (`TelegramFile::create`).
    #[must_use]
    pub fn create(caption: impl Into<String>) -> Self {
        Self::new().content(caption)
    }

    /// Set the caption (`content`). Dropped for video notes and stickers.
    #[must_use]
    pub fn content(mut self, caption: impl Into<String>) -> Self {
        let caption = caption.into();
        self.caption = (!caption.is_empty()).then_some(caption);
        self
    }

    /// Alias of [`content`](Self::content).
    #[must_use]
    pub fn caption(self, caption: impl Into<String>) -> Self {
        self.content(caption)
    }

    /// Attach a file of the given type (`file`). A string that names an existing local file is
    /// uploaded; any other string is sent as a URL or `file_id`.
    #[must_use]
    pub fn file(mut self, file: impl Into<InputFile>, kind: FileType) -> Self {
        self.kind = kind;
        self.file = Some(file.into());
        self
    }

    /// Attach an existing Telegram `file_id`, skipping the local file check (`fileId`).
    #[must_use]
    pub fn file_id(self, file_id: impl Into<String>, kind: FileType) -> Self {
        self.file(InputFile::remote(file_id), kind)
    }

    /// Attach a file by URL, skipping the local file check (`url`).
    #[must_use]
    pub fn url(self, url: impl Into<String>, kind: FileType) -> Self {
        self.file(InputFile::remote(url), kind)
    }

    /// Attach a photo.
    #[must_use]
    pub fn photo(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::Photo)
    }

    /// Attach an audio file.
    #[must_use]
    pub fn audio(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::Audio)
    }

    /// Attach a document.
    #[must_use]
    pub fn document(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::Document)
    }

    /// Attach a video.
    #[must_use]
    pub fn video(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::Video)
    }

    /// Attach an animation (GIF or soundless video).
    #[must_use]
    pub fn animation(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::Animation)
    }

    /// Attach a voice message.
    #[must_use]
    pub fn voice(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::Voice)
    }

    /// Attach a video note (`videoNote`).
    #[must_use]
    pub fn video_note(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::VideoNote)
    }

    /// Attach a sticker.
    #[must_use]
    pub fn sticker(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::Sticker)
    }

    /// Attach a live photo (`livePhoto`).
    #[must_use]
    pub fn live_photo(self, file: impl Into<InputFile>) -> Self {
        self.file(file, FileType::LivePhoto)
    }

    /// Set explicit caption entities instead of a parse mode (`captionEntities`).
    #[must_use]
    pub fn caption_entities(mut self, entities: Value) -> Self {
        self.options.param("caption_entities", entities);
        self
    }

    /// Show the caption above the media (`showCaptionAboveMedia`).
    #[must_use]
    pub fn show_caption_above_media(mut self, show: bool) -> Self {
        self.options.param("show_caption_above_media", show);
        self
    }

    /// The file type.
    #[must_use]
    pub fn file_type(&self) -> FileType {
        self.kind
    }

    /// The attached file, if any.
    #[must_use]
    pub fn get_file(&self) -> Option<&InputFile> {
        self.file.as_ref()
    }

    /// Whether the file is uploaded with `multipart/form-data` (`hasFile`).
    #[must_use]
    pub fn has_file(&self) -> bool {
        self.file.as_ref().is_some_and(InputFile::is_upload)
    }

    /// The caption, if any.
    #[must_use]
    pub fn get_caption(&self) -> Option<&str> {
        self.caption.as_deref()
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// The Bot API payload without `chat_id`. An uploaded file is not part of it (see
    /// [`has_file`](Self::has_file)); a URL or `file_id` is, under the type's field name.
    #[must_use]
    pub fn payload(&self) -> Value {
        let mut payload = Map::new();

        if let Some(InputFile::Remote { value }) = &self.file {
            payload.insert(self.kind.as_str().into(), Value::String(value.clone()));
        }

        if self.kind.supports_caption()
            && let Some(caption) = &self.caption
        {
            payload.insert("caption".into(), Value::String(caption.clone()));

            if let Some(mode) = self.parse_mode {
                payload.insert("parse_mode".into(), Value::String(mode.as_str().to_owned()));
            }
        }

        self.options.apply(&mut payload);

        Value::Object(payload)
    }

    /// The request parameters and uploads.
    pub(crate) fn request(&self) -> Result<(Map<String, Value>, Vec<Upload>)> {
        let file = self
            .file
            .as_ref()
            .ok_or_else(|| ApiError::new("A Telegram file needs a file to send.", 400))?;

        file.validate()?;

        let Value::Object(params) = self.payload() else {
            unreachable!("the payload is an object")
        };

        let uploads = if file.is_upload() {
            vec![Upload {
                name: self.kind.as_str().to_owned(),
                file: file.clone(),
            }]
        } else {
            Vec::new()
        };

        Ok((params, uploads))
    }
}

/// One item of a [`TelegramMediaGroup`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MediaItem {
    kind: FileType,
    media: InputFile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caption: Option<String>,
}

/// An album of 2 to 10 photos, videos, audio files or documents (`TelegramMediaGroup`).
///
/// ```
/// use laravel_telegram::TelegramMediaGroup;
///
/// let album = TelegramMediaGroup::create()
///     .photo("https://example.com/one.jpg", Some("First"))
///     .photo("https://example.com/two.jpg", None);
///
/// assert_eq!(album.payload()["media"][0]["caption"], "First");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramMediaGroup {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    media: Vec<MediaItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parse_mode: Option<ParseMode>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    plain: bool,
    #[serde(flatten)]
    options: SendOptions,
}

shared_options!(TelegramMediaGroup);
parse_mode_options!(TelegramMediaGroup);

/// The parameters `sendMediaGroup` accepts besides `media`.
const MEDIA_GROUP_PARAMS: [&str; 9] = [
    "business_connection_id",
    "message_thread_id",
    "direct_messages_topic_id",
    "disable_notification",
    "protect_content",
    "allow_paid_broadcast",
    "message_effect_id",
    "suggested_post_parameters",
    "reply_parameters",
];

impl TelegramMediaGroup {
    /// An empty album (`TelegramMediaGroup::create`).
    #[must_use]
    pub fn create() -> Self {
        Self::default()
    }

    /// Add a photo.
    #[must_use]
    pub fn photo(self, media: impl Into<InputFile>, caption: Option<&str>) -> Self {
        self.add(FileType::Photo, media.into(), caption)
    }

    /// Add a video.
    #[must_use]
    pub fn video(self, media: impl Into<InputFile>, caption: Option<&str>) -> Self {
        self.add(FileType::Video, media.into(), caption)
    }

    /// Add an audio file.
    #[must_use]
    pub fn audio(self, media: impl Into<InputFile>, caption: Option<&str>) -> Self {
        self.add(FileType::Audio, media.into(), caption)
    }

    /// Add a document.
    #[must_use]
    pub fn document(self, media: impl Into<InputFile>, caption: Option<&str>) -> Self {
        self.add(FileType::Document, media.into(), caption)
    }

    /// Add a live photo (`livePhoto`).
    #[must_use]
    pub fn live_photo(self, media: impl Into<InputFile>, caption: Option<&str>) -> Self {
        self.add(FileType::LivePhoto, media.into(), caption)
    }

    fn add(mut self, kind: FileType, media: InputFile, caption: Option<&str>) -> Self {
        self.media.push(MediaItem {
            kind,
            media,
            caption: caption.map(str::to_owned),
        });
        self
    }

    /// How many items the album holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.media.len()
    }

    /// Whether the album is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.media.is_empty()
    }

    /// Whether any item is uploaded with `multipart/form-data` (`hasAttachments`).
    #[must_use]
    pub fn has_attachments(&self) -> bool {
        self.media.iter().any(|item| item.media.is_upload())
    }

    pub(crate) fn send_options(&self) -> &SendOptions {
        &self.options
    }

    /// The `sendMediaGroup` payload without `chat_id`. Uploaded items are referenced as
    /// `attach://file0`, `attach://file1`, ...; captions carry the album's parse mode.
    #[must_use]
    pub fn payload(&self) -> Value {
        self.payload_with(self.parse_mode)
    }

    pub(crate) fn payload_with(&self, parse_mode: Option<ParseMode>) -> Value {
        let mut all = Map::new();
        self.options.apply(&mut all);

        let mut payload: Map<String, Value> = all
            .into_iter()
            .filter(|(key, _)| MEDIA_GROUP_PARAMS.contains(&key.as_str()))
            .collect();

        let mut attachment = 0;
        let media: Vec<Value> = self
            .media
            .iter()
            .map(|item| {
                let mut entry = Map::new();
                entry.insert("type".into(), Value::String(item.kind.as_str().to_owned()));

                let reference = match &item.media {
                    InputFile::Remote { value } => value.clone(),
                    _ => {
                        let name = format!("attach://file{attachment}");
                        attachment += 1;
                        name
                    }
                };
                entry.insert("media".into(), Value::String(reference));

                if let Some(caption) = &item.caption {
                    entry.insert("caption".into(), Value::String(caption.clone()));

                    if let Some(mode) = parse_mode {
                        entry.insert("parse_mode".into(), Value::String(mode.as_str().to_owned()));
                    }
                }

                Value::Object(entry)
            })
            .collect();

        payload.insert("media".into(), Value::Array(media));

        Value::Object(payload)
    }

    /// The request parameters and uploads, with the given parse mode for captions.
    pub(crate) fn request(&self, parse_mode: Option<ParseMode>) -> Result<(Map<String, Value>, Vec<Upload>)> {
        if self.media.is_empty() {
            return Err(ApiError::new("A Telegram media group needs at least one item.", 400).into());
        }

        for item in &self.media {
            item.media.validate()?;
        }

        let Value::Object(params) = self.payload_with(parse_mode) else {
            unreachable!("the payload is an object")
        };

        let uploads = self
            .media
            .iter()
            .filter(|item| item.media.is_upload())
            .enumerate()
            .map(|(index, item)| Upload {
                name: format!("file{index}"),
                file: item.media.clone(),
            })
            .collect();

        Ok((params, uploads))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_values_are_validated() {
        assert!(InputFile::remote("https://example.com/a.png").validate().is_ok());
        assert!(InputFile::remote("AgACAgIAAxkBAAI-x_1").validate().is_ok());
        assert!(InputFile::remote("not a file").validate().is_err());
        assert!(InputFile::remote("").validate().is_err());
    }

    #[test]
    fn auto_uploads_existing_files_only() {
        assert!(InputFile::auto(file!()).is_upload() || !Path::new(file!()).is_file());
        assert!(!InputFile::auto("https://example.com/a.png").is_upload());
    }

    #[test]
    fn file_types_parse_and_name_methods() {
        assert_eq!("video_note".parse::<FileType>().unwrap(), FileType::VideoNote);
        assert_eq!(FileType::VideoNote.method(), "sendVideoNote");
        assert!(
            "gif"
                .parse::<FileType>()
                .unwrap_err()
                .description()
                .contains("Supported types")
        );
        assert!(!FileType::Sticker.supports_caption());
    }
}
