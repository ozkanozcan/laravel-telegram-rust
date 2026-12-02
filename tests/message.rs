//! Port of the PHP `TelegramMessageTest`, plus the serde round trip the queue relies on.

use laravel_telegram::{ChatId, InlineButton, ParseMode, TelegramMessage};
use serde_json::json;

#[test]
fn create_with_text() {
    let message = TelegramMessage::create("Hello World");

    assert_eq!(message.get_text(), Some("Hello World"));
}

#[test]
fn payload_contains_text() {
    let payload = TelegramMessage::create("Hello").payload();

    assert_eq!(payload["text"], "Hello");
}

#[test]
fn parse_mode_html() {
    let payload = TelegramMessage::create("Hello").html().payload();

    assert_eq!(payload["parse_mode"], "HTML");
}

#[test]
fn parse_mode_markdown() {
    let payload = TelegramMessage::create("Hello").markdown().payload();

    assert_eq!(payload["parse_mode"], "Markdown");
}

#[test]
fn parse_mode_markdown_v2() {
    let payload = TelegramMessage::create("Hello").markdown_v2().payload();

    assert_eq!(payload["parse_mode"], "MarkdownV2");
}

#[test]
fn disable_preview() {
    let payload = TelegramMessage::create("Hello").disable_preview().payload();

    assert_eq!(payload["disable_web_page_preview"], true);
}

#[test]
fn silent_message() {
    let payload = TelegramMessage::create("Hello").silent().payload();

    assert_eq!(payload["disable_notification"], true);
}

#[test]
fn inline_button() {
    let payload = TelegramMessage::create("Hello")
        .button("Click me", "https://example.com")
        .payload();

    let keyboard = &payload["reply_markup"]["inline_keyboard"];

    assert_eq!(keyboard.as_array().map(Vec::len), Some(1));
    assert_eq!(keyboard[0][0]["text"], "Click me");
    assert_eq!(keyboard[0][0]["url"], "https://example.com");
    assert!(keyboard[0][0].get("callback_data").is_none());
}

#[test]
fn callback_button() {
    let payload = TelegramMessage::create("Hello")
        .callback_button("Approve", "approve:42")
        .payload();

    let button = &payload["reply_markup"]["inline_keyboard"][0][0];

    assert_eq!(button["callback_data"], "approve:42");
    assert!(button.get("url").is_none());
}

#[test]
fn multiple_buttons_separate_rows() {
    let payload = TelegramMessage::create("Hello")
        .button("Button 1", "https://one.com")
        .button("Button 2", "https://two.com")
        .payload();

    assert_eq!(
        payload["reply_markup"]["inline_keyboard"].as_array().map(Vec::len),
        Some(2)
    );
}

#[test]
fn button_row() {
    let payload = TelegramMessage::create("Hello")
        .button_row([
            InlineButton::url("A", "https://a.com"),
            InlineButton::url("B", "https://b.com"),
        ])
        .payload();

    let keyboard = payload["reply_markup"]["inline_keyboard"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    assert_eq!(keyboard.len(), 1);
    assert_eq!(keyboard[0].as_array().map(Vec::len), Some(2));
}

#[test]
fn chat_id_override() {
    let message = TelegramMessage::create("Hello").to(123_456_789_i64);

    assert_eq!(message.get_chat_id(), Some(&ChatId::Id(123_456_789)));
}

#[test]
fn no_parse_mode_by_default() {
    let payload = TelegramMessage::create("Hello").payload();

    assert!(payload.get("parse_mode").is_none());
    assert!(payload.get("disable_web_page_preview").is_none());
    assert!(payload.get("disable_notification").is_none());
    assert!(payload.get("reply_markup").is_none());
}

#[test]
fn content_alias() {
    let message = TelegramMessage::new().content("Test content");

    assert_eq!(message.get_text(), Some("Test content"));
}

#[test]
fn unset_text_builds_an_empty_string() {
    assert_eq!(TelegramMessage::new().get_text(), None);
    assert_eq!(TelegramMessage::new().payload()["text"], "");
}

#[test]
fn explicit_false_flags_are_kept_so_they_can_override_defaults() {
    let payload = TelegramMessage::create("Hello")
        .set_disable_preview(false)
        .set_silent(false)
        .payload();

    assert_eq!(payload["disable_web_page_preview"], false);
    assert_eq!(payload["disable_notification"], false);
}

#[test]
fn chat_id_parses_numbers_and_usernames() {
    assert_eq!(ChatId::parse("-1001234"), ChatId::Id(-1001234));
    assert_eq!(ChatId::parse("@channel"), ChatId::Username("@channel".into()));
    assert_eq!(json!(ChatId::parse("42")), json!(42));
    assert_eq!(json!(ChatId::parse("@channel")), json!("@channel"));
}

#[test]
fn parse_mode_from_str() {
    assert_eq!("html".parse::<ParseMode>(), Ok(ParseMode::Html));
    assert_eq!("MarkdownV2".parse::<ParseMode>(), Ok(ParseMode::MarkdownV2));
    assert!("rtf".parse::<ParseMode>().is_err());
}

#[test]
fn survives_a_serde_round_trip() {
    let message = TelegramMessage::create("Deploy done")
        .html()
        .silent()
        .to("@ops")
        .button("Open", "https://example.com")
        .callback_button("Ack", "ack");

    let encoded = serde_json::to_string(&message).unwrap();
    let decoded: TelegramMessage = serde_json::from_str(&encoded).unwrap();

    assert_eq!(decoded, message);
}
