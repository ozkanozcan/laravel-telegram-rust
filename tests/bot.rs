//! Port of the PHP `TelegramBotTest` and the routing half of `TelegramChannelTest`.
//! Every request goes to a local wiremock server, never to Telegram.

use std::time::Duration;

use laravel_telegram::{
    ApiError, ApiResponse, BotConfig, ChannelError, ChatId, Error, ParseMode, TelegramBot, TelegramMessage,
};
use serde_json::{Map, Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "test_token_123";

fn config(server: &MockServer) -> BotConfig {
    BotConfig::new(TOKEN)
        .api_url(format!("{}/bot", server.uri()))
        .retry(0, Duration::ZERO)
}

fn bot(server: &MockServer) -> TelegramBot {
    TelegramBot::new(config(server)).unwrap()
}

fn ok(result: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": result }))
}

async fn received_body(server: &MockServer) -> Value {
    let requests = server.received_requests().await.unwrap();

    serde_json::from_slice(&requests[0].body).unwrap()
}

#[tokio::test]
async fn missing_token_returns_channel_error_without_calling_telegram() {
    let server = MockServer::start().await;
    let mut settings = config(&server);
    settings.token = String::new();

    let bot = TelegramBot::new(settings).unwrap();

    let error = bot
        .send_message(123, TelegramMessage::create("Hello"))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Channel(ChannelError::MissingToken)));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[test]
fn error_code_helpers() {
    let too_many = ApiError::new("Too Many Requests", 429);
    let forbidden = ApiError::new("Forbidden", 403);
    let bad_request = ApiError::new("Bad Request", 400);

    assert!(too_many.is_rate_limit());
    assert!(!too_many.is_bot_blocked());

    assert!(forbidden.is_bot_blocked());
    assert!(!forbidden.is_rate_limit());

    assert!(bad_request.is_bad_request());
    assert_eq!(too_many.description(), "Too Many Requests");
    assert_eq!(too_many.code(), 429);
    assert_eq!(too_many.to_string(), "Telegram API Error [429]: Too Many Requests");
}

#[test]
fn channel_error_factories() {
    let chat = ChannelError::missing_chat_id().to_string();
    let token = ChannelError::missing_token().to_string();
    let notifiable = ChannelError::invalid_notifiable("app::models::User").to_string();

    assert!(chat.contains("chat_id"));
    assert!(token.contains("TELEGRAM_BOT_TOKEN"));
    assert!(notifiable.contains("app::models::User"));
}

#[tokio::test]
async fn send_message_posts_json_to_the_token_url_with_defaults() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendMessage")))
        .and(body_json(json!({
            "chat_id": 987_654_321,
            "text": "Hello",
            "parse_mode": "HTML",
        })))
        .respond_with(ok(json!({ "message_id": 1 })))
        .expect(1)
        .mount(&server)
        .await;

    let result = bot(&server)
        .send_message(987_654_321, TelegramMessage::create("Hello"))
        .await
        .unwrap();

    assert_eq!(result, json!({ "message_id": 1 }));
}

#[tokio::test]
async fn plain_strings_are_accepted_as_messages() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendMessage")))
        .respond_with(ok(json!({ "message_id": 2 })))
        .mount(&server)
        .await;

    bot(&server).send_message("@channel", "Plain text").await.unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["chat_id"], "@channel");
    assert_eq!(body["text"], "Plain text");
}

#[tokio::test]
async fn message_settings_win_over_configured_defaults() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({})))
        .mount(&server)
        .await;

    let mut settings = config(&server);
    settings.parse_mode = Some(ParseMode::Html);
    settings.disable_web_page_preview = true;
    settings.disable_notification = true;

    let bot = TelegramBot::new(settings).unwrap();

    bot.send_message(1, TelegramMessage::create("a").markdown().set_silent(false))
        .await
        .unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["parse_mode"], "Markdown");
    assert_eq!(body["disable_notification"], false);
    assert_eq!(body["disable_web_page_preview"], true);
}

#[tokio::test]
async fn defaults_are_omitted_when_not_configured() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({})))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).parse_mode(None)).unwrap();

    bot.send_message(1, "a").await.unwrap();

    let body = received_body(&server).await;

    assert!(body.get("parse_mode").is_none());
    assert!(body.get("disable_notification").is_none());
    assert!(body.get("disable_web_page_preview").is_none());
}

#[tokio::test]
async fn inline_keyboard_is_sent_as_reply_markup() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({})))
        .mount(&server)
        .await;

    let message = TelegramMessage::create("Deploy").button("Open", "https://example.com");

    bot(&server).send_message(1, message).await.unwrap();

    let body = received_body(&server).await;

    assert_eq!(
        body["reply_markup"],
        json!({ "inline_keyboard": [[{ "text": "Open", "url": "https://example.com" }]] })
    );
}

#[tokio::test]
async fn telegram_errors_become_api_errors() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "ok": false,
            "error_code": 400,
            "description": "Bad Request: chat not found",
        })))
        .mount(&server)
        .await;

    let error = bot(&server).send_message(1, "a").await.unwrap_err();

    let Error::Api(api) = error else {
        panic!("expected an API error");
    };

    assert!(api.is_bad_request());
    assert_eq!(api.description(), "Bad Request: chat not found");
    assert_eq!(api.to_string(), "Telegram API Error [400]: Bad Request: chat not found");
}

#[tokio::test]
async fn non_json_error_bodies_fall_back_to_the_http_status() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>Bad Gateway</html>"))
        .mount(&server)
        .await;

    let error = bot(&server).get_me().await.unwrap_err();

    assert_eq!(error.telegram_error_code(), Some(502));
    assert!(error.to_string().contains("Unknown Telegram API error"));
}

#[tokio::test]
async fn rate_limits_are_retried_then_succeed() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({
            "ok": false,
            "error_code": 429,
            "description": "Too Many Requests: retry after 0",
            "parameters": { "retry_after": 0 },
        })))
        .up_to_n_times(2)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({ "message_id": 9 })))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).retry(3, Duration::ZERO)).unwrap();

    let result = bot.send_message(1, "a").await.unwrap();

    assert_eq!(result["message_id"], 9);
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn rate_limits_give_up_after_the_configured_retries() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({
            "ok": false,
            "error_code": 429,
            "description": "Too Many Requests",
            "parameters": { "retry_after": 0 },
        })))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).retry(2, Duration::ZERO)).unwrap();

    let error = bot.send_message(1, "a").await.unwrap_err();

    assert_eq!(error.telegram_error_code(), Some(429));
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn other_errors_are_not_retried() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "ok": false,
            "error_code": 403,
            "description": "Forbidden: bot was blocked by the user",
        })))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).retry(3, Duration::ZERO)).unwrap();

    let error = bot.send_message(1, "a").await.unwrap_err();

    assert!(matches!(error, Error::Api(ref api) if api.is_bot_blocked()));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn send_photo_and_document_merge_extras() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendPhoto")))
        .and(body_json(json!({
            "chat_id": 5,
            "photo": "https://example.com/a.png",
            "caption": "Look",
        })))
        .respond_with(ok(json!({ "message_id": 3 })))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendDocument")))
        .and(body_json(json!({ "chat_id": 5, "document": "file_id_1" })))
        .respond_with(ok(json!({ "message_id": 4 })))
        .expect(1)
        .mount(&server)
        .await;

    let bot = bot(&server);
    let mut extras = Map::new();
    extras.insert("caption".into(), json!("Look"));

    bot.send_photo_with(5, "https://example.com/a.png", extras)
        .await
        .unwrap();
    bot.send_document(5, "file_id_1").await.unwrap();
}

#[tokio::test]
async fn get_me_returns_the_bot() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getMe")))
        .respond_with(ok(json!({
            "id": 42,
            "is_bot": true,
            "first_name": "Notifier",
            "username": "notifier_bot",
            "can_join_groups": true,
        })))
        .mount(&server)
        .await;

    let me = bot(&server).get_me().await.unwrap();

    assert_eq!(me.id, 42);
    assert_eq!(me.username.as_deref(), Some("notifier_bot"));
    assert_eq!(me.first_name, "Notifier");
    assert_eq!(me.extra["can_join_groups"], true);
}

#[tokio::test]
async fn raw_request_reaches_any_method() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getChat")))
        .and(body_json(json!({ "chat_id": "@x" })))
        .respond_with(ok(json!({ "id": 1 })))
        .mount(&server)
        .await;

    let result = bot(&server)
        .request("getChat", json!({ "chat_id": "@x" }))
        .await
        .unwrap();

    assert_eq!(result["id"], 1);
}

#[tokio::test]
async fn transport_errors_never_contain_the_token() {
    let bot = TelegramBot::new(
        BotConfig::new("123456:SECRET-TOKEN")
            .api_url("http://127.0.0.1:1/bot")
            .retry(0, Duration::ZERO)
            .timeouts(Duration::from_secs(2), Duration::from_secs(2)),
    )
    .unwrap();

    let error = bot.send_message(1, "a").await.unwrap_err();

    assert!(matches!(error, Error::Http(_)));
    assert!(!format!("{error} {error:?}").contains("SECRET-TOKEN"));
}

#[test]
fn debug_output_redacts_the_token_and_proxy() {
    let settings = BotConfig::new("123456:SECRET-TOKEN").proxy("http://user:pass@proxy:8080");

    let output = format!("{settings:?}");

    assert!(!output.contains("SECRET-TOKEN"));
    assert!(!output.contains("user:pass"));
    assert!(output.contains("redacted"));
}

#[test]
fn an_invalid_proxy_is_a_config_error() {
    let error = TelegramBot::new(BotConfig::new("t").proxy("not a url")).unwrap_err();

    assert!(matches!(error, Error::Config(_)));
}

#[tokio::test]
async fn deliver_uses_the_notifiable_route() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({ "message_id": 1 })))
        .mount(&server)
        .await;

    let result = bot(&server)
        .deliver(Some("987654321"), TelegramMessage::create("Hello"))
        .await
        .unwrap();

    assert_eq!(result, json!({ "message_id": 1 }));
    assert_eq!(received_body(&server).await["chat_id"], 987_654_321);
}

#[tokio::test]
async fn deliver_prefers_the_message_chat_override() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({ "message_id": 2 })))
        .mount(&server)
        .await;

    bot(&server)
        .deliver(Some("987654321"), TelegramMessage::create("Hello").to(111_111_111))
        .await
        .unwrap();

    assert_eq!(received_body(&server).await["chat_id"], 111_111_111);
}

#[tokio::test]
async fn deliver_falls_back_to_the_configured_chat() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({})))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).chat_id("@ops")).unwrap();

    bot.deliver(Some(""), TelegramMessage::create("Hello")).await.unwrap();
    bot.deliver(None, TelegramMessage::create("Hello")).await.unwrap();

    let requests = server.received_requests().await.unwrap();

    for request in requests {
        let body: Value = serde_json::from_slice(&request.body).unwrap();

        assert_eq!(body["chat_id"], "@ops");
    }
}

#[tokio::test]
async fn deliver_fails_without_any_chat_and_does_not_call_telegram() {
    let server = MockServer::start().await;

    let error = bot(&server)
        .deliver(None, TelegramMessage::create("Hello"))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Channel(ChannelError::MissingChatId)));
    assert!(error.to_string().contains("chat_id"));
    assert!(server.received_requests().await.unwrap().is_empty());
    assert_eq!(ChatId::parse(" 7 "), ChatId::Id(7));
}

#[tokio::test]
async fn api_url_without_the_bot_suffix_still_reaches_the_token_path() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getMe")))
        .respond_with(ok(json!({ "id": 1, "first_name": "B" })))
        .expect(1)
        .mount(&server)
        .await;

    let bot = TelegramBot::new(BotConfig::new(TOKEN).api_url(format!("{}/", server.uri()))).unwrap();

    assert_eq!(bot.get_me().await.unwrap().id, 1);
    assert_eq!(BotConfig::default().api_url, "https://api.telegram.org/bot");
}

#[tokio::test]
async fn request_raw_returns_the_whole_envelope() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/setWebhook")))
        .and(body_json(json!({ "url": "https://example.com/hook" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "result": true,
            "description": "Webhook was set",
        })))
        .expect(1)
        .mount(&server)
        .await;

    let response = bot(&server)
        .request_raw("setWebhook", json!({ "url": "https://example.com/hook" }))
        .await
        .unwrap();

    assert!(response.ok);
    assert_eq!(response.result, Some(json!(true)));
    assert_eq!(response.description.as_deref(), Some("Webhook was set"));
    assert_eq!(response.status, 200);
    assert_eq!(response.error_code, None);
    assert_eq!(
        serde_json::to_value(&response).unwrap(),
        json!({ "ok": true, "result": true, "description": "Webhook was set" })
    );
    assert_eq!(response.into_result().unwrap(), json!(true));
}

#[tokio::test]
async fn request_raw_keeps_the_telegram_refusal_as_data() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "ok": false,
            "error_code": 400,
            "description": "Bad Request: bad webhook: HTTPS url must be provided for webhook",
            "parameters": { "migrate_to_chat_id": -100 },
        })))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).retry(3, Duration::ZERO)).unwrap();
    let response = bot
        .request_raw("setWebhook", json!({ "url": "http://x" }))
        .await
        .unwrap();

    assert!(!response.ok);
    assert_eq!(response.status, 400);
    assert_eq!(response.error_code, Some(400));
    assert_eq!(response.parameters, Some(json!({ "migrate_to_chat_id": -100 })));
    assert_eq!(response.result, None);
    assert_eq!(server.received_requests().await.unwrap().len(), 1, "400 is not retried");

    let error = response.into_result().unwrap_err();

    assert!(matches!(error, Error::Api(ref api) if api.is_bad_request()));
    assert!(error.to_string().contains("HTTPS url must be provided"));

    // `request` is unchanged: the same answer is an error there.
    let error = bot
        .request("setWebhook", json!({ "url": "http://x" }))
        .await
        .unwrap_err();

    assert_eq!(error.telegram_error_code(), Some(400));
}

#[tokio::test]
async fn request_raw_retries_rate_limits_like_request() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({
            "ok": false,
            "error_code": 429,
            "description": "Too Many Requests: retry after 0",
            "parameters": { "retry_after": 0 },
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({ "message_id": 9 })))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).retry(3, Duration::ZERO)).unwrap();
    let response = bot.request_raw("sendMessage", json!({ "chat_id": 1 })).await.unwrap();

    assert!(response.ok);
    assert_eq!(response.result.unwrap()["message_id"], 9);
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn request_raw_returns_the_last_rate_limit_answer_when_retries_run_out() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({
            "ok": false,
            "error_code": 429,
            "description": "Too Many Requests",
            "parameters": { "retry_after": 0 },
        })))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(config(&server).retry(2, Duration::ZERO)).unwrap();
    let response = bot.request_raw("sendMessage", json!({ "chat_id": 1 })).await.unwrap();

    assert!(!response.ok);
    assert_eq!(response.error_code, Some(429));
    assert_eq!(response.retry_after(), Some(0));
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn request_raw_fails_for_transport_errors_and_answers_that_are_not_envelopes() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/html")))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>Bad Gateway</html>"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/noOk")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "result": true })))
        .mount(&server)
        .await;

    let bot = bot(&server);

    let error = bot.request_raw("html", json!({})).await.unwrap_err();
    assert!(matches!(error, Error::Api(ref api) if api.code() == 502));

    let error = bot.request_raw("noOk", json!({})).await.unwrap_err();
    assert!(matches!(error, Error::Api(_)));

    let offline = TelegramBot::new(
        BotConfig::new(TOKEN)
            .api_url("http://127.0.0.1:1/bot")
            .retry(0, Duration::ZERO),
    )
    .unwrap();
    let error = offline.request_raw("getMe", json!({})).await.unwrap_err();

    assert!(matches!(error, Error::Http(_)));
    assert!(!error.to_string().contains(TOKEN));
}

#[tokio::test]
async fn request_raw_needs_a_token_and_strips_it_from_descriptions() {
    let server = MockServer::start().await;

    let error = TelegramBot::new(BotConfig::new("").api_url(format!("{}/bot", server.uri())))
        .unwrap()
        .request_raw("getMe", json!({}))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Channel(ChannelError::MissingToken)));
    assert!(server.received_requests().await.unwrap().is_empty());

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "ok": false,
            "error_code": 404,
            "description": format!("Not Found: bot{TOKEN}"),
        })))
        .mount(&server)
        .await;

    let response = bot(&server).request_raw("getMe", json!({})).await.unwrap();

    assert!(!response.description.unwrap().contains(TOKEN));
}

#[test]
fn api_response_reads_and_writes_the_envelope() {
    let response: ApiResponse = serde_json::from_value(json!({
        "ok": false,
        "error_code": 429,
        "description": "Too Many Requests",
        "parameters": { "retry_after": 3 },
        "future_field": 1,
    }))
    .unwrap();

    assert_eq!(response.extra["future_field"], 1);
    assert_eq!(response.retry_after(), Some(3));

    let error = response.into_result().unwrap_err();

    assert!(matches!(error, Error::Api(ref api) if api.is_rate_limit() && api.retry_after() == Some(3)));
}
