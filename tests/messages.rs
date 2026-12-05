//! The message types of the PHP notification channel: request payloads, uploads, keyboards and
//! shared options. Every request goes to a local wiremock server, never to Telegram.

use std::time::Duration;

use laravel_telegram::{
    BotConfig, Error, FileType, InlineButton, InputFile, KeyboardButton, ParseMode, TelegramBot, TelegramContact,
    TelegramContent, TelegramDice, TelegramFile, TelegramLocation, TelegramMediaGroup, TelegramMessage, TelegramPoll,
    TelegramRichMessage, TelegramRichMessageDraft, TelegramVenue, chunk_text,
};
use serde_json::{Map, Value, json};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const TOKEN: &str = "test_token_123";

fn bot(server: &MockServer) -> TelegramBot {
    TelegramBot::new(
        BotConfig::new(TOKEN)
            .api_url(format!("{}/bot", server.uri()))
            .retry(0, Duration::ZERO),
    )
    .unwrap()
}

async fn answering(server: &MockServer) {
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": { "message_id": 1 } })))
        .mount(server)
        .await;
}

async fn requests(server: &MockServer) -> Vec<Request> {
    server.received_requests().await.unwrap()
}

fn json_body(request: &Request) -> Value {
    serde_json::from_slice(&request.body).unwrap()
}

/// Send one message and return the method path and the JSON body.
async fn sent(content: impl Into<TelegramContent>) -> (String, Value) {
    let server = MockServer::start().await;
    answering(&server).await;

    bot(&server).send_to(42, content).await.unwrap();

    let requests = requests(&server).await;
    assert_eq!(requests.len(), 1);

    (
        requests[0]
            .url
            .path()
            .trim_start_matches(&format!("/bot{TOKEN}/"))
            .to_owned(),
        json_body(&requests[0]),
    )
}

fn map(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

#[tokio::test]
async fn a_photo_by_url_is_sent_as_json_with_the_default_parse_mode() {
    let (method, body) = sent(
        TelegramFile::create("Look")
            .photo("https://example.com/a.jpg")
            .button("Open", "https://example.com"),
    )
    .await;

    assert_eq!(method, "sendPhoto");
    assert_eq!(
        body,
        json!({
            "chat_id": 42,
            "photo": "https://example.com/a.jpg",
            "caption": "Look",
            "parse_mode": "HTML",
            "reply_markup": { "inline_keyboard": [[{ "text": "Open", "url": "https://example.com" }]] },
        })
    );
}

#[tokio::test]
async fn every_file_type_uses_its_method_and_field() {
    let cases = [
        (FileType::Document, "sendDocument", "document"),
        (FileType::Photo, "sendPhoto", "photo"),
        (FileType::Audio, "sendAudio", "audio"),
        (FileType::Video, "sendVideo", "video"),
        (FileType::Animation, "sendAnimation", "animation"),
        (FileType::Voice, "sendVoice", "voice"),
        (FileType::VideoNote, "sendVideoNote", "video_note"),
        (FileType::Sticker, "sendSticker", "sticker"),
        (FileType::LivePhoto, "sendLivePhoto", "live_photo"),
    ];

    for (kind, expected_method, field) in cases {
        let (method, body) = sent(TelegramFile::create("Caption").file_id("FILE_id-1", kind)).await;

        assert_eq!(method, expected_method);
        assert_eq!(body[field], "FILE_id-1");
        assert_eq!(body.get("caption").is_some(), kind.supports_caption(), "{kind}");
    }
}

#[tokio::test]
async fn the_shortcuts_pick_the_file_type() {
    let shortcuts = [
        (TelegramFile::new().audio("https://e.x/a.mp3"), "sendAudio"),
        (TelegramFile::new().document("https://e.x/a.pdf"), "sendDocument"),
        (TelegramFile::new().video("https://e.x/a.mp4"), "sendVideo"),
        (TelegramFile::new().animation("https://e.x/a.gif"), "sendAnimation"),
        (TelegramFile::new().voice("https://e.x/a.ogg"), "sendVoice"),
        (TelegramFile::new().video_note("https://e.x/a.mp4"), "sendVideoNote"),
        (TelegramFile::new().sticker("https://e.x/a.webp"), "sendSticker"),
        (TelegramFile::new().live_photo("https://e.x/a.jpg"), "sendLivePhoto"),
    ];

    for (file, expected) in shortcuts {
        assert_eq!(TelegramContent::from(file).method(), expected);
    }
}

#[tokio::test]
async fn invalid_file_identifiers_and_missing_files_fail_before_sending() {
    let server = MockServer::start().await;
    answering(&server).await;
    let bot = bot(&server);

    let invalid = bot
        .send_to(1, TelegramFile::new().url("not a url", FileType::Photo))
        .await
        .unwrap_err();
    let missing = bot.send_to(1, TelegramFile::create("No file")).await.unwrap_err();
    let unreadable = bot
        .send_to(1, TelegramFile::new().photo(InputFile::path("/does/not/exist.png")))
        .await
        .unwrap_err();

    assert!(invalid.to_string().contains("Invalid file identifier: not a url"));
    assert_eq!(invalid.telegram_error_code(), Some(400));
    assert!(missing.to_string().contains("needs a file"));
    assert!(unreadable.to_string().contains("Failed to open file"));
    assert!(requests(&server).await.is_empty());
}

#[tokio::test]
async fn an_uploaded_file_is_sent_as_multipart() {
    let server = MockServer::start().await;
    answering(&server).await;

    bot(&server)
        .send_to(
            -100,
            TelegramFile::create("Report")
                .document(InputFile::bytes(b"%PDF-1.4 data".to_vec(), "report.pdf"))
                .callback_button("Ack", "ack:1")
                .protect_content(true),
        )
        .await
        .unwrap();

    let request = &requests(&server).await[0];
    let content_type = request.headers.get("content-type").unwrap().to_str().unwrap();
    let body = String::from_utf8_lossy(&request.body);

    assert_eq!(request.url.path(), format!("/bot{TOKEN}/sendDocument"));
    assert!(content_type.starts_with("multipart/form-data"));
    assert!(body.contains(r#"name="chat_id""#) && body.contains("-100"));
    assert!(body.contains(r#"name="caption""#) && body.contains("Report"));
    assert!(body.contains(r#"name="protect_content""#) && body.contains("true"));
    assert!(body.contains(r#"name="reply_markup""#) && body.contains(r#""callback_data":"ack:1""#));
    assert!(body.contains(r#"name="document"; filename="report.pdf""#));
    assert!(body.contains("%PDF-1.4 data"));
}

#[tokio::test]
async fn a_local_path_is_uploaded_under_its_file_name() {
    let directory = std::env::temp_dir().join(format!("laravel-telegram-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("photo.png");
    std::fs::write(&file, b"PNGDATA").unwrap();

    let server = MockServer::start().await;
    answering(&server).await;

    bot(&server)
        .send_to(7, TelegramFile::new().photo(file.to_str().unwrap()))
        .await
        .unwrap();

    let body = String::from_utf8_lossy(&requests(&server).await[0].body).into_owned();
    std::fs::remove_dir_all(&directory).unwrap();

    assert!(body.contains(r#"name="photo"; filename="photo.png""#));
    assert!(body.contains("PNGDATA"));
}

#[tokio::test]
async fn a_media_group_by_url_is_sent_as_json() {
    let (method, body) = sent(
        TelegramMediaGroup::create()
            .photo("https://e.x/1.jpg", Some("First"))
            .video("https://e.x/2.mp4", None)
            .silent()
            .button("Ignored", "https://e.x"),
    )
    .await;

    assert_eq!(method, "sendMediaGroup");
    assert_eq!(
        body,
        json!({
            "chat_id": 42,
            "disable_notification": true,
            "media": [
                { "type": "photo", "media": "https://e.x/1.jpg", "caption": "First", "parse_mode": "HTML" },
                { "type": "video", "media": "https://e.x/2.mp4" },
            ],
        })
    );
}

#[tokio::test]
async fn a_media_group_with_uploads_attaches_them() {
    let server = MockServer::start().await;
    answering(&server).await;

    bot(&server)
        .send_to(
            5,
            TelegramMediaGroup::create()
                .markdown()
                .photo(InputFile::bytes(b"ONE".to_vec(), "one.jpg"), Some("*One*"))
                .photo("https://e.x/2.jpg", None)
                .document(InputFile::bytes(b"TWO".to_vec(), "two.pdf"), None),
        )
        .await
        .unwrap();

    let body = String::from_utf8_lossy(&requests(&server).await[0].body).into_owned();

    assert!(body.contains(r#""media":"attach://file0""#));
    assert!(body.contains(r#""media":"attach://file1""#));
    assert!(body.contains(r#""parse_mode":"Markdown""#));
    assert!(body.contains(r#"name="file0"; filename="one.jpg""#) && body.contains("ONE"));
    assert!(body.contains(r#"name="file1"; filename="two.pdf""#) && body.contains("TWO"));
}

#[tokio::test]
async fn location_venue_contact_and_dice_payloads() {
    let (method, body) = sent(
        TelegramLocation::create(41.0, 29.0)
            .horizontal_accuracy(15.5)
            .live_period(600)
            .heading(90)
            .proximity_alert_radius(100),
    )
    .await;
    assert_eq!(method, "sendLocation");
    assert_eq!(
        body,
        json!({
            "chat_id": 42, "latitude": 41.0, "longitude": 29.0, "horizontal_accuracy": 15.5,
            "live_period": 600, "heading": 90, "proximity_alert_radius": 100,
        })
    );

    let (method, body) = sent(
        TelegramVenue::create(41.0, 29.0, "Office", "Main St 1")
            .foursquare_id("4sq")
            .foursquare_type("food")
            .google_place_id("gp")
            .google_place_type("cafe"),
    )
    .await;
    assert_eq!(method, "sendVenue");
    assert_eq!(
        body,
        json!({
            "chat_id": 42, "latitude": 41.0, "longitude": 29.0, "title": "Office", "address": "Main St 1",
            "foursquare_id": "4sq", "foursquare_type": "food", "google_place_id": "gp", "google_place_type": "cafe",
        })
    );

    let (method, body) = sent(
        TelegramContact::create("+905551112233")
            .first_name("Ada")
            .last_name("Lovelace")
            .vcard("BEGIN:VCARD"),
    )
    .await;
    assert_eq!(method, "sendContact");
    assert_eq!(
        body,
        json!({
            "chat_id": 42, "phone_number": "+905551112233", "first_name": "Ada", "last_name": "Lovelace",
            "vcard": "BEGIN:VCARD",
        })
    );

    let (method, body) = sent(TelegramDice::create().emoji("\u{1F3AF}")).await;
    assert_eq!(method, "sendDice");
    assert_eq!(body, json!({ "chat_id": 42, "emoji": "\u{1F3AF}" }));

    let (_, body) = sent(TelegramDice::create()).await;
    assert_eq!(body, json!({ "chat_id": 42 }));
}

#[tokio::test]
async fn poll_and_quiz_payloads() {
    let (method, body) = sent(
        TelegramPoll::create("Lunch?")
            .choices(["Pizza", "Sushi"])
            .is_anonymous(false)
            .allows_multiple_answers(true)
            .open_period(60)
            .description("Vote now")
            .description_parse_mode(ParseMode::Html)
            .country_codes(["TR", "DE"]),
    )
    .await;
    assert_eq!(method, "sendPoll");
    assert_eq!(
        body,
        json!({
            "chat_id": 42,
            "question": "Lunch?",
            "options": [{ "text": "Pizza" }, { "text": "Sushi" }],
            "is_anonymous": false,
            "allows_multiple_answers": true,
            "open_period": 60,
            "description": "Vote now",
            "description_parse_mode": "HTML",
            "country_codes": ["TR", "DE"],
        })
    );

    let (_, body) = sent(
        TelegramPoll::create("2 + 2?")
            .choices(["3", "4"])
            .quiz([1])
            .explanation("Basic math")
            .close_date(1_900_000_000),
    )
    .await;
    assert_eq!(body["type"], "quiz");
    assert_eq!(body["correct_option_ids"], json!([1]));
    assert_eq!(body["explanation"], "Basic math");
    assert_eq!(body["close_date"], 1_900_000_000);
}

#[tokio::test]
async fn rich_messages_and_drafts() {
    let (method, body) = sent(
        TelegramRichMessage::create()
            .heading("Paid", 1)
            .paragraph("Thanks")
            .list_block([json!("Plan: Pro")])
            .media("receipt", json!({ "type": "photo", "media": "https://e.x/r.jpg" }))
            .button("View", "https://e.x/i"),
    )
    .await;
    assert_eq!(method, "sendRichMessage");
    assert_eq!(
        body["rich_message"]["blocks"][0],
        json!({ "type": "heading", "text": "Paid", "size": 1 })
    );
    assert_eq!(
        body["rich_message"]["blocks"][2]["items"][0]["blocks"][0],
        json!({ "type": "paragraph", "text": "Plan: Pro" })
    );
    assert_eq!(body["rich_message"]["media"][0]["id"], "receipt");
    assert_eq!(body["reply_markup"]["inline_keyboard"][0][0]["text"], "View");

    let (_, body) = sent(TelegramRichMessage::create()).await;
    assert_eq!(body["rich_message"], json!({}));

    let (method, body) = sent(
        TelegramRichMessageDraft::create()
            .markdown("Thinking...")
            .draft_id(7)
            .can_stop(true)
            .rich(|message| message.silent().button("x", "https://e.x")),
    )
    .await;
    assert_eq!(method, "sendRichMessageDraft");
    assert_eq!(
        body,
        json!({ "chat_id": 42, "draft_id": 7, "can_stop": true, "rich_message": { "markdown": "Thinking..." } })
    );
}

#[tokio::test]
async fn invalid_drafts_and_media_ids_fail_before_sending() {
    let server = MockServer::start().await;
    answering(&server).await;
    let bot = bot(&server);

    let no_id = bot
        .send_to(1, TelegramRichMessageDraft::create().markdown("x"))
        .await
        .unwrap_err();
    let zero = bot
        .send_to(1, TelegramRichMessageDraft::create().draft_id(0))
        .await
        .unwrap_err();
    let media = bot
        .send_to(1, TelegramRichMessage::create().media("bad id!", json!({})))
        .await
        .unwrap_err();

    assert!(no_id.to_string().contains("draft identifier"));
    assert!(zero.to_string().contains("non-zero"));
    assert!(media.to_string().contains("Invalid rich message media identifier"));
    assert!(requests(&server).await.is_empty());
}

#[tokio::test]
async fn a_finalized_draft_is_a_rich_message() {
    let server = MockServer::start().await;
    answering(&server).await;

    let draft = TelegramRichMessageDraft::create().markdown("Done").draft_id(3);
    bot(&server).finalize_draft(9, &draft).await.unwrap();

    let request = &requests(&server).await[0];
    assert_eq!(request.url.path(), format!("/bot{TOKEN}/sendRichMessage"));
    assert_eq!(
        json_body(request),
        json!({ "chat_id": 9, "rich_message": { "markdown": "Done" } })
    );
}

#[test]
fn inline_buttons_layout_styles_and_web_apps() {
    let message = TelegramMessage::create("x")
        .button("A", "https://a")
        .callback_button("B", "b")
        .button_with_web_app("C", "https://c")
        .disabled_button("D")
        .button_row([InlineButton::url("E", "https://e")
            .style("danger")
            .icon_custom_emoji_id("123")])
        .columns(2);

    assert_eq!(
        message.payload()["reply_markup"],
        json!({ "inline_keyboard": [
            [{ "text": "A", "url": "https://a" }, { "text": "B", "callback_data": "b" }],
            [{ "text": "C", "web_app": { "url": "https://c" } }, { "text": "D", "disabled": {} }],
            [{ "text": "E", "url": "https://e", "style": "danger", "icon_custom_emoji_id": "123" }],
        ]})
    );
    assert_eq!(message.get_inline_keyboard().len(), 5);
}

#[test]
fn reply_keyboards_force_reply_and_custom_markup() {
    let keyboard = TelegramMessage::create("x")
        .keyboard("Yes")
        .keyboard("No")
        .keyboard_button(KeyboardButton::new("Share").request_contact(true))
        .force_reply(true);

    assert_eq!(
        keyboard.payload()["reply_markup"],
        json!({
            "keyboard": [
                [
                    { "text": "Yes", "request_contact": false, "request_location": false },
                    { "text": "No", "request_contact": false, "request_location": false },
                ],
                [{ "text": "Share", "request_contact": true, "request_location": false }],
            ],
            "one_time_keyboard": true,
            "resize_keyboard": true,
            "force_reply": true,
        })
    );

    let last_wins = TelegramMessage::create("x").keyboard("Yes").button("A", "https://a");
    assert!(last_wins.payload()["reply_markup"].get("inline_keyboard").is_some());

    let custom = TelegramMessage::create("x")
        .button("A", "https://a")
        .keyboard_markup(json!({ "remove_keyboard": true }));
    assert_eq!(custom.payload()["reply_markup"], json!({ "remove_keyboard": true }));
}

#[test]
fn shared_options_reach_the_payload_and_options_win() {
    let mut ephemeral = Map::new();
    ephemeral.insert("extra".into(), json!(1));

    let payload = map(TelegramMessage::create("x")
        .message_thread_id(12)
        .protect_content(true)
        .business_connection_id("biz")
        .direct_messages_topic_id(3)
        .allow_paid_broadcast(true)
        .message_effect_id("effect")
        .reply_parameters(json!({ "message_id": 5 }))
        .suggested_post_parameters(json!({ "price": 1 }))
        .receiver_user_id(99)
        .callback_query_id("cq")
        .replace_callback_query_message(true)
        .ephemeral_message_parameters(ephemeral)
        .entities(json!([{ "type": "bold", "offset": 0, "length": 1 }]))
        .link_preview_options(json!({ "is_disabled": true }))
        .option("text", "overridden")
        .payload());

    assert_eq!(payload["message_thread_id"], 12);
    assert_eq!(payload["protect_content"], true);
    assert_eq!(payload["business_connection_id"], "biz");
    assert_eq!(payload["direct_messages_topic_id"], 3);
    assert_eq!(payload["allow_paid_broadcast"], true);
    assert_eq!(payload["message_effect_id"], "effect");
    assert_eq!(payload["reply_parameters"], json!({ "message_id": 5 }));
    assert_eq!(payload["suggested_post_parameters"], json!({ "price": 1 }));
    assert_eq!(
        payload["ephemeral_message_parameters"],
        json!({ "receiver_user_id": 99, "callback_query_id": "cq", "replace_callback_query_message": true, "extra": 1 })
    );
    assert_eq!(payload["entities"][0]["type"], "bold");
    assert_eq!(payload["link_preview_options"], json!({ "is_disabled": true }));
    assert_eq!(payload["text"], "overridden");
}

#[tokio::test]
async fn normal_sends_without_the_configured_parse_mode() {
    let (_, body) = sent(TelegramMessage::create("1 < 2").normal()).await;

    assert_eq!(body, json!({ "chat_id": 42, "text": "1 < 2" }));
}

#[test]
fn lines_and_escaping() {
    let message = TelegramMessage::create("")
        .markdown_v2()
        .line("*Title*")
        .escaped_line("1.5 + 2 = 3.5!")
        .line_if(false, "hidden")
        .line_if(true, "shown");

    assert_eq!(message.get_text(), Some("*Title*\n1\\.5 \\+ 2 \\= 3\\.5\\!\nshown\n"));
    assert_eq!(
        TelegramMessage::escape_legacy_markdown("a_b*c`d[e]"),
        "a\\_b\\*c\\`d\\[e]"
    );
    assert_eq!(TelegramMessage::escape_markdown("(x)"), "\\(x\\)");

    let legacy = TelegramMessage::new().markdown().escaped_line("snake_case");
    assert_eq!(legacy.get_text(), Some("snake\\_case\n"));

    let html = TelegramMessage::new().html().escaped_line("a_b");
    assert_eq!(html.get_text(), Some("a_b\n"));
}

#[test]
fn chunking_prefers_newlines_then_spaces() {
    assert_eq!(chunk_text("short", 10), vec!["short"]);
    assert_eq!(chunk_text("aaaa bbbb\ncccc dddd", 12), vec!["aaaa bbbb", "cccc dddd"]);
    assert_eq!(chunk_text("aaaa bbbb cccc", 10), vec!["aaaa bbbb", "cccc"]);
    assert_eq!(chunk_text("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    assert_eq!(chunk_text("\u{e7}\u{e7}\u{e7}\u{e7}\u{e7}", 2).len(), 3);
    assert_eq!(chunk_text(&"x".repeat(5000), 9000).len(), 2);
}

#[tokio::test]
async fn a_chunked_message_is_sent_in_parts_with_the_keyboard_last() {
    let server = MockServer::start().await;
    answering(&server).await;

    let result = bot(&server)
        .send_message(
            1,
            TelegramMessage::create("first part\nsecond part")
                .chunk(12)
                .button("Open", "https://e.x"),
        )
        .await
        .unwrap();

    let bodies: Vec<Value> = requests(&server).await.iter().map(json_body).collect();

    assert_eq!(result.as_array().map(Vec::len), Some(2));
    assert_eq!(bodies[0]["text"], "first part");
    assert!(bodies[0].get("reply_markup").is_none());
    assert_eq!(bodies[1]["text"], "second part");
    assert_eq!(bodies[1]["reply_markup"]["inline_keyboard"][0][0]["text"], "Open");
}

#[tokio::test]
async fn send_when_false_skips_delivery() {
    let server = MockServer::start().await;
    answering(&server).await;
    let bot = bot(&server);

    let skipped = bot
        .deliver_content(Some("1"), TelegramPoll::create("Q").send_when(false).into())
        .await
        .unwrap();
    bot.deliver_content(Some("1"), TelegramDice::create().send_when(true).into())
        .await
        .unwrap();

    assert_eq!(skipped, Value::Null);
    assert_eq!(requests(&server).await.len(), 1);
}

#[tokio::test]
async fn send_uses_the_message_chat_then_the_default_chat() {
    let server = MockServer::start().await;
    answering(&server).await;

    let configured = TelegramBot::new(
        BotConfig::new(TOKEN)
            .api_url(server.uri())
            .chat_id("@ops")
            .retry(0, Duration::ZERO),
    )
    .unwrap();

    configured.send(TelegramDice::create()).await.unwrap();
    configured.send(TelegramDice::create().to(5)).await.unwrap();

    let without_chat = bot(&server).send(TelegramDice::create()).await.unwrap_err();

    let bodies: Vec<Value> = requests(&server).await.iter().map(json_body).collect();
    assert_eq!(bodies[0]["chat_id"], "@ops");
    assert_eq!(bodies[1]["chat_id"], 5);
    assert!(matches!(without_chat, Error::Channel(_)));
}

#[test]
fn content_serializes_tagged_and_reads_0_1_messages() {
    let poll = TelegramContent::from(TelegramPoll::create("Q").choices(["a", "b"]).to(5).token("secret"));
    let json = serde_json::to_value(&poll).unwrap();

    assert_eq!(json["kind"], "poll");
    assert_eq!(serde_json::from_value::<TelegramContent>(json).unwrap(), poll);

    let legacy = json!({ "text": "Hi", "parse_mode": "HTML", "chat_id": 1, "inline_keyboard": [[{ "text": "A", "url": "https://a" }]] });
    let content: TelegramContent = serde_json::from_value(legacy).unwrap();

    assert_eq!(
        content,
        TelegramMessage::create("Hi").html().to(1).button("A", "https://a")
    );
    assert_eq!(content.get_text(), Some("Hi"));
    assert!(!format!("{poll:?}").contains("secret"));
}

#[test]
fn content_checks() {
    assert!(TelegramContent::from(TelegramMessage::new()).check().is_err());
    assert!(TelegramContent::from("x".repeat(4097)).check().is_err());
    assert!(
        TelegramContent::from(TelegramMessage::create("x".repeat(4097)).chunk(4096))
            .check()
            .is_ok()
    );
    assert!(TelegramContent::from(TelegramFile::create("caption")).check().is_err());
    assert!(TelegramContent::from(TelegramMediaGroup::create()).check().is_err());
    assert!(TelegramContent::from(TelegramDice::create()).check().is_ok());
}

#[test]
fn file_payload_accessors() {
    let file = TelegramFile::create("c")
        .sticker("CAACAgIAAxk")
        .bot("support")
        .send_when(false);

    assert_eq!(file.file_type(), FileType::Sticker);
    assert!(!file.has_file());
    assert_eq!(file.payload(), json!({ "sticker": "CAACAgIAAxk" }));
    assert_eq!(file.get_bot(), Some("support"));
    assert!(!file.can_send());
    assert_eq!(file.get_payload_value("sticker"), Some(json!("CAACAgIAAxk")));
    assert!(file.to_not_given());
}
