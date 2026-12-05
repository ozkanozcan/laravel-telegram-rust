//! Webhook support without the framework: Bot API methods, secret check, update parsing and the
//! verifier. Updates come from `fixtures/webhook-updates.json`; requests go to a local wiremock
//! server, never to Telegram.

use std::time::Duration;

use laravel_telegram::webhook::{DEFAULT_MAX_BODY_BYTES, is_valid_secret};
use laravel_telegram::{
    BotConfig, CallbackAnswer, Error, SECRET_TOKEN_HEADER, TelegramBot, Update, UpdateKind, WebhookConfig,
    WebhookError, WebhookInfo, WebhookVerifier, verify_secret_token,
};
use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "test_token_123";
const SECRET: &str = "s3cr3t_Token-1";

fn fixtures() -> Value {
    serde_json::from_str(include_str!("../fixtures/webhook-updates.json")).unwrap()
}

fn fixture_body(name: &str) -> Vec<u8> {
    serde_json::to_vec(&fixtures()[name]["update"]).unwrap()
}

fn bot(server: &MockServer) -> TelegramBot {
    TelegramBot::new(
        BotConfig::new(TOKEN)
            .api_url(format!("{}/bot", server.uri()))
            .retry(0, Duration::ZERO),
    )
    .unwrap()
}

fn ok(result: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": result }))
}

fn kind_from_str(kind: &str) -> UpdateKind {
    match kind {
        "message" => UpdateKind::Message,
        "edited_message" => UpdateKind::EditedMessage,
        "channel_post" => UpdateKind::ChannelPost,
        "edited_channel_post" => UpdateKind::EditedChannelPost,
        "callback_query" => UpdateKind::CallbackQuery,
        "my_chat_member" => UpdateKind::MyChatMember,
        "poll" => UpdateKind::Poll,
        "inline_query" => UpdateKind::InlineQuery,
        "chat_join_request" => UpdateKind::ChatJoinRequest,
        _ => UpdateKind::Unknown,
    }
}

#[test]
fn every_fixture_parses_with_its_kind_and_chat_id() {
    let fixtures = fixtures();

    for (name, case) in fixtures.as_object().unwrap() {
        let update = Update::parse(&fixture_body(name)).unwrap_or_else(|error| panic!("{name}: {error}"));

        assert_eq!(
            update.update_id,
            case["update"]["update_id"].as_i64().unwrap(),
            "{name}"
        );
        assert_eq!(update.kind(), kind_from_str(case["kind"].as_str().unwrap()), "{name}");
        assert_eq!(update.kind().as_str(), case["kind"].as_str().unwrap(), "{name}");
        assert_eq!(update.chat_id(), case["chat_id"].as_i64(), "{name}");
    }
}

#[test]
fn message_fields_are_typed_and_unknown_fields_are_ignored() {
    let update = Update::parse(&fixture_body("message")).unwrap();
    let message = update.message.as_ref().unwrap();
    let from = message.from.as_ref().unwrap();
    let chat = message.chat.as_ref().unwrap();

    assert_eq!(message.message_id, 1365);
    assert_eq!(message.text.as_deref(), Some("/start hello"));
    assert_eq!(message.entities[0].kind, "bot_command");
    assert_eq!(message.entities[0].length, 6);
    assert_eq!(from.username.as_deref(), Some("ada"));
    assert_eq!(from.language_code.as_deref(), Some("tr"));
    assert_eq!(chat.kind, "private");
    assert_eq!(update.any_message().map(|message| message.message_id), Some(1365));
}

#[test]
fn media_callback_and_membership_fields_are_typed() {
    let post = Update::parse(&fixture_body("channel_post")).unwrap();
    let document = post.channel_post.unwrap().document.unwrap();
    assert_eq!(document.file_name.as_deref(), Some("notes.pdf"));
    assert_eq!(document.file_size, Some(20480));

    let edited = Update::parse(&fixture_body("edited_channel_post")).unwrap();
    let photo = edited.edited_channel_post.unwrap().photo;
    assert_eq!(photo.len(), 2);
    assert_eq!(photo[1].width, 1280);
    assert_eq!(photo[1].file_size, None);

    let callback = Update::parse(&fixture_body("callback_query")).unwrap();
    let query = callback.callback_query.unwrap();
    assert_eq!(query.id, "4382bfdwdsb323b2d9");
    assert_eq!(query.data.as_deref(), Some("approve:7"));
    assert_eq!(query.message.unwrap().text.as_deref(), Some("Approve the deploy?"));

    let member = Update::parse(&fixture_body("my_chat_member")).unwrap();
    let change = member.my_chat_member.unwrap();
    assert_eq!(change.old_chat_member.unwrap().status, "member");
    assert_eq!(change.new_chat_member.unwrap().status, "kicked");
}

#[test]
fn invalid_bodies_are_refused() {
    assert!(matches!(
        Update::parse(b"not json"),
        Err(WebhookError::InvalidUpdate(_))
    ));
    assert!(matches!(Update::parse(b"[1,2]"), Err(WebhookError::InvalidUpdate(_))));
    assert!(matches!(Update::parse(b"{}"), Err(WebhookError::InvalidUpdate(_))));
    assert!(matches!(
        Update::parse(br#"{"update_id":0}"#),
        Err(WebhookError::InvalidUpdate(_))
    ));
    assert!(matches!(Update::parse(b""), Err(WebhookError::InvalidUpdate(_))));
}

#[test]
fn bodies_over_the_limit_are_refused() {
    let body = fixture_body("message");

    assert!(Update::parse_with_limit(&body, body.len()).is_ok());
    assert_eq!(
        Update::parse_with_limit(&body, body.len() - 1),
        Err(WebhookError::BodyTooLarge)
    );

    let huge = vec![b' '; DEFAULT_MAX_BODY_BYTES + 1];
    assert_eq!(Update::parse(&huge), Err(WebhookError::BodyTooLarge));
}

#[test]
fn the_secret_token_must_match_and_an_empty_secret_refuses() {
    assert_eq!(verify_secret_token(Some(SECRET), SECRET), Ok(()));
    assert_eq!(
        verify_secret_token(Some("wrong"), SECRET),
        Err(WebhookError::InvalidSecretToken)
    );
    assert_eq!(
        verify_secret_token(Some("s3cr3t_Token-2"), SECRET),
        Err(WebhookError::InvalidSecretToken)
    );
    assert_eq!(
        verify_secret_token(Some(""), SECRET),
        Err(WebhookError::InvalidSecretToken)
    );
    assert_eq!(verify_secret_token(None, SECRET), Err(WebhookError::InvalidSecretToken));
    assert_eq!(verify_secret_token(Some(""), ""), Err(WebhookError::MissingSecret));
    assert_eq!(verify_secret_token(None, ""), Err(WebhookError::MissingSecret));
    assert_eq!(SECRET_TOKEN_HEADER, "X-Telegram-Bot-Api-Secret-Token");
}

#[test]
fn the_verifier_checks_method_secret_size_and_json_in_order() {
    let verifier = WebhookVerifier::new(SECRET);
    let body = fixture_body("message");

    let update = verifier.verify("POST", Some(SECRET), &body).unwrap();
    assert_eq!(update.kind(), UpdateKind::Message);

    let error = verifier.verify("GET", Some(SECRET), &body).unwrap_err();
    assert_eq!((error.clone(), error.status()), (WebhookError::MethodNotAllowed, 405));

    let error = verifier.verify("POST", Some("nope"), b"not json").unwrap_err();
    assert_eq!((error.clone(), error.status()), (WebhookError::InvalidSecretToken, 401));

    let error = verifier.verify("POST", Some(SECRET), b"not json").unwrap_err();
    assert_eq!(error.status(), 400);

    let error = verifier
        .clone()
        .max_body_bytes(10)
        .verify("POST", Some(SECRET), &body)
        .unwrap_err();
    assert_eq!((error.clone(), error.status()), (WebhookError::BodyTooLarge, 413));

    let error = WebhookVerifier::new("").verify("POST", Some(""), &body).unwrap_err();
    assert_eq!((error.clone(), error.status()), (WebhookError::MissingSecret, 500));

    assert!(!format!("{verifier:?}").contains(SECRET));
    assert_eq!(verifier.clone().max_body_bytes(0).body_limit(), DEFAULT_MAX_BODY_BYTES);
}

#[test]
fn secret_tokens_follow_telegram_rules() {
    assert!(is_valid_secret("abc_DEF-123"));
    assert!(is_valid_secret(&"a".repeat(256)));
    assert!(!is_valid_secret(""));
    assert!(!is_valid_secret(&"a".repeat(257)));
    assert!(!is_valid_secret("has space"));
    assert!(!is_valid_secret("ünicode"));

    assert_eq!(WebhookConfig::new(" ").validate(), Err(WebhookError::MissingUrl));
    assert_eq!(
        WebhookConfig::new("https://example.com/hook")
            .secret_token("bad token")
            .validate(),
        Err(WebhookError::InvalidSecret)
    );
    assert_eq!(
        WebhookConfig::new("https://example.com/hook")
            .secret_token(SECRET)
            .validate(),
        Ok(())
    );
}

#[tokio::test]
async fn set_webhook_sends_every_option() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/setWebhook")))
        .and(body_json(json!({
            "url": "https://example.com/telegram/webhook",
            "secret_token": SECRET,
            "allowed_updates": ["message", "callback_query"],
            "max_connections": 40,
            "drop_pending_updates": true,
            "ip_address": "203.0.113.7",
        })))
        .respond_with(ok(json!(true)))
        .expect(1)
        .mount(&server)
        .await;

    bot(&server)
        .set_webhook(
            &WebhookConfig::new("https://example.com/telegram/webhook")
                .secret_token(SECRET)
                .allowed_updates(["message", "callback_query"])
                .max_connections(40)
                .drop_pending_updates(true)
                .ip_address("203.0.113.7"),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn set_webhook_sends_only_the_url_by_default() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/setWebhook")))
        .and(body_json(json!({ "url": "https://example.com/hook" })))
        .respond_with(ok(json!(true)))
        .expect(1)
        .mount(&server)
        .await;

    bot(&server)
        .set_webhook(&WebhookConfig::new("https://example.com/hook"))
        .await
        .unwrap();
}

#[tokio::test]
async fn invalid_webhook_settings_are_refused_without_a_request() {
    let server = MockServer::start().await;
    let bot = bot(&server);

    let error = bot.set_webhook(&WebhookConfig::default()).await.unwrap_err();
    assert!(matches!(&error, Error::Api(api) if api.is_bad_request()));

    let error = bot
        .set_webhook(&WebhookConfig::new("https://example.com/hook").secret_token("no spaces allowed"))
        .await
        .unwrap_err();
    assert!(matches!(&error, Error::Api(api) if api.is_bad_request()));

    let error = bot.answer_callback_query(&CallbackAnswer::new("")).await.unwrap_err();
    assert!(matches!(&error, Error::Api(api) if api.is_bad_request()));

    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn delete_webhook_sends_drop_pending_updates() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/deleteWebhook")))
        .and(body_json(json!({ "drop_pending_updates": true })))
        .respond_with(ok(json!(true)))
        .expect(1)
        .mount(&server)
        .await;

    bot(&server).delete_webhook(true).await.unwrap();
}

#[tokio::test]
async fn get_webhook_info_is_typed() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getWebhookInfo")))
        .respond_with(ok(json!({
            "url": "https://example.com/hook",
            "has_custom_certificate": false,
            "pending_update_count": 3,
            "last_error_date": 1764633600,
            "last_error_message": "Wrong response from the webhook: 500 Internal Server Error",
            "max_connections": 40,
            "ip_address": "203.0.113.7",
            "allowed_updates": ["message"],
            "some_future_field": 1
        })))
        .mount(&server)
        .await;

    let info = bot(&server).get_webhook_info().await.unwrap();

    assert_eq!(
        info,
        WebhookInfo {
            url: "https://example.com/hook".into(),
            has_custom_certificate: false,
            pending_update_count: 3,
            ip_address: Some("203.0.113.7".into()),
            last_error_date: Some(1_764_633_600),
            last_error_message: Some("Wrong response from the webhook: 500 Internal Server Error".into()),
            last_synchronization_error_date: None,
            max_connections: Some(40),
            allowed_updates: Some(vec!["message".into()]),
        }
    );
}

#[tokio::test]
async fn get_webhook_info_reports_an_unexpected_result() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getWebhookInfo")))
        .respond_with(ok(json!("not an object")))
        .mount(&server)
        .await;

    let error = bot(&server).get_webhook_info().await.unwrap_err();

    assert!(error.to_string().contains("Unexpected getWebhookInfo result"));
    assert!(!error.to_string().contains(TOKEN));
}

#[tokio::test]
async fn answer_callback_query_sends_the_answer() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/answerCallbackQuery")))
        .and(body_json(json!({
            "callback_query_id": "4382bfdwdsb323b2d9",
            "text": "Approved",
            "show_alert": true,
            "url": "https://example.com/deploys/7",
            "cache_time": 5,
        })))
        .respond_with(ok(json!(true)))
        .expect(1)
        .mount(&server)
        .await;

    bot(&server)
        .answer_callback_query(
            &CallbackAnswer::new("4382bfdwdsb323b2d9")
                .text("Approved")
                .show_alert(true)
                .url("https://example.com/deploys/7")
                .cache_time(5),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn answer_callback_query_sends_only_the_id_by_default() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/answerCallbackQuery")))
        .and(body_json(json!({ "callback_query_id": "q1" })))
        .respond_with(ok(json!(true)))
        .expect(1)
        .mount(&server)
        .await;

    bot(&server)
        .answer_callback_query(&CallbackAnswer::new("q1"))
        .await
        .unwrap();
}
