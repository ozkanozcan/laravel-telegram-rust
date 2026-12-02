//! Request URLs, payloads, errors and retries, driven by `fixtures/telegram.json`, which the PHP package runs too.
//! Every request goes to a local wiremock server, never to Telegram.

use std::time::Duration;

use laravel_telegram::{BotConfig, ChatId, Error, InlineButton, ParseMode, TelegramBot, TelegramMessage};
use serde_json::{Map, Value, json};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/telegram.json")).expect("the fixture should be valid JSON")
}

fn cases(name: &str) -> Vec<Value> {
    fixture()[name]
        .as_array()
        .unwrap_or_else(|| panic!("fixture section [{name}] should be an array"))
        .clone()
}

fn token() -> String {
    fixture()["token"].as_str().expect("fixture token").to_owned()
}

fn text(value: &Value, key: &str) -> String {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("[{key}] should be a string in {value}"))
        .to_owned()
}

fn chat_id(value: &Value) -> ChatId {
    serde_json::from_value(value.clone()).unwrap_or_else(|_| panic!("[{value}] should be a chat id"))
}

fn parse_mode(value: &Value) -> Option<ParseMode> {
    value.as_str().map(|mode| mode.parse().expect("a known parse mode"))
}

fn message(ops: &[Value]) -> TelegramMessage {
    let mut message = TelegramMessage::new();

    for op in ops {
        message = match op["op"].as_str().expect("op name") {
            "text" => message.text(text(op, "value")),
            "content" => message.content(text(op, "value")),
            "html" => message.html(),
            "markdown" => message.markdown(),
            "markdown_v2" => message.markdown_v2(),
            "parse_mode" => message.parse_mode(parse_mode(&op["value"]).expect("a parse mode")),
            "disable_preview" => message.set_disable_preview(op["value"].as_bool().unwrap_or(true)),
            "silent" => message.set_silent(op["value"].as_bool().unwrap_or(true)),
            "to" => message.to(chat_id(&op["value"])),
            "button" => message.button(text(op, "text"), text(op, "url")),
            "callback_button" => message.callback_button(text(op, "text"), text(op, "data")),
            "button_row" => message.button_row(
                op["buttons"]
                    .as_array()
                    .expect("buttons")
                    .iter()
                    .map(|button| serde_json::from_value::<InlineButton>(button.clone()).expect("a button")),
            ),
            other => panic!("unknown op [{other}]"),
        };
    }

    message
}

fn config(server: &MockServer, token: &str) -> BotConfig {
    BotConfig::new(token)
        .api_url(server.uri())
        .parse_mode(None)
        .retry(0, Duration::ZERO)
}

async fn bodies(server: &MockServer) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|request| serde_json::from_slice(&request.body).expect("a JSON body"))
        .collect()
}

async fn answering_ok(server: &MockServer) {
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": { "message_id": 1 } })))
        .mount(server)
        .await;
}

#[test]
fn request_urls() {
    for case in cases("request_urls") {
        let mut settings = BotConfig::new(text(&case, "token"));

        settings.api_url = case["api_url"].as_str().unwrap_or_default().to_owned();

        let bot = TelegramBot::new(settings).unwrap();

        assert_eq!(
            bot.endpoint(&text(&case, "method")),
            text(&case, "expected_url"),
            "{}",
            case["id"]
        );
    }
}

#[test]
fn message_serialization() {
    for case in cases("message_serialization") {
        let message = message(case["ops"].as_array().unwrap());

        assert_eq!(message.payload(), case["expected_payload"], "{}", case["id"]);
        assert_eq!(
            message.get_chat_id().map(ToString::to_string),
            case["expected_chat_id"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| case["expected_chat_id"].as_i64().map(|id| id.to_string())),
            "{}",
            case["id"]
        );
    }
}

#[tokio::test]
async fn send_message_payloads() {
    for case in cases("send_message") {
        let server = MockServer::start().await;
        answering_ok(&server).await;

        let defaults = &case["config"];
        let mut settings = config(&server, &token());

        settings.parse_mode = parse_mode(&defaults["parse_mode"]);
        settings.disable_web_page_preview = defaults["disable_web_page_preview"].as_bool().unwrap();
        settings.disable_notification = defaults["disable_notification"].as_bool().unwrap();

        let bot = TelegramBot::new(settings).unwrap();
        let message = match &case["message"] {
            Value::String(plain) => TelegramMessage::from(plain.as_str()),
            spec => message(spec["ops"].as_array().unwrap()),
        };

        bot.send_message(chat_id(&case["chat_id"]), message).await.unwrap();

        assert_eq!(
            bodies(&server).await,
            vec![case["expected_body"].clone()],
            "{}",
            case["id"]
        );
    }
}

#[tokio::test]
async fn media_payloads() {
    for case in cases("media") {
        let server = MockServer::start().await;
        answering_ok(&server).await;

        let mut settings = config(&server, &token());

        if let Some(defaults) = case.get("config") {
            settings.parse_mode = parse_mode(&defaults["parse_mode"]);
            settings.disable_web_page_preview = defaults["disable_web_page_preview"].as_bool().unwrap_or(false);
            settings.disable_notification = defaults["disable_notification"].as_bool().unwrap_or(false);
        }

        let bot = TelegramBot::new(settings).unwrap();
        let extras: Map<String, Value> = case["extras"].as_object().unwrap().clone();
        let target = chat_id(&case["chat_id"]);
        let media = text(&case, "media");

        match text(&case, "method").as_str() {
            "sendPhoto" => bot.send_photo_with(target, media, extras).await.unwrap(),
            "sendDocument" => bot.send_document_with(target, media, extras).await.unwrap(),
            other => panic!("unknown method [{other}]"),
        };

        let requests = server.received_requests().await.unwrap();

        assert_eq!(requests.len(), 1, "{}", case["id"]);
        assert_eq!(
            requests[0].url.path(),
            format!("/bot{}/{}", token(), text(&case, "method")),
            "{}",
            case["id"]
        );
        assert_eq!(
            bodies(&server).await,
            vec![case["expected_body"].clone()],
            "{}",
            case["id"]
        );
    }
}

#[tokio::test]
async fn missing_token_errors() {
    for case in cases("missing_token") {
        let server = MockServer::start().await;
        let bot = TelegramBot::new(config(&server, "")).unwrap();

        let result = match text(&case, "call").as_str() {
            "send_message" => bot.send_message(1, TelegramMessage::create("x")).await,
            "send_message_plain" => bot.send_message(1, "x").await,
            "send_photo" => bot.send_photo(1, "p").await,
            "send_document" => bot.send_document(1, "d").await,
            "get_me" => bot.get_me().await.map(|_| Value::Null),
            "request" => bot.request("getUpdates", json!({})).await,
            other => panic!("unknown call [{other}]"),
        };

        let error = result.unwrap_err();

        assert!(matches!(error, Error::Channel(_)), "{}", case["id"]);
        assert!(
            error.to_string().contains(&text(&case, "expected_message_contains")),
            "{}",
            case["id"]
        );
        assert_eq!(
            server.received_requests().await.unwrap().len() as u64,
            case["expected_requests"].as_u64().unwrap(),
            "{}",
            case["id"]
        );
    }
}

#[tokio::test]
async fn responses_errors_and_retries() {
    for case in cases("responses") {
        let server = MockServer::start().await;

        for step in case["sequence"].as_array().unwrap() {
            let status = u16::try_from(step["status"].as_u64().unwrap()).unwrap();
            let template = match &step["body"] {
                Value::String(raw) => ResponseTemplate::new(status).set_body_string(raw.clone()),
                body => ResponseTemplate::new(status).set_body_json(body.clone()),
            };

            Mock::given(method("POST"))
                .respond_with(template)
                .up_to_n_times(1)
                .mount(&server)
                .await;
        }

        let settings = config(&server, &token()).retry(
            u32::try_from(case["retry_times"].as_u64().unwrap()).unwrap(),
            Duration::ZERO,
        );
        let bot = TelegramBot::new(settings).unwrap();

        let result = bot.request("sendMessage", json!({ "chat_id": 1, "text": "x" })).await;

        assert_eq!(
            server.received_requests().await.unwrap().len() as u64,
            case["expected_requests"].as_u64().unwrap(),
            "{}",
            case["id"]
        );

        let expected = &case["expected"];

        if expected["ok"].as_bool() == Some(true) {
            assert_eq!(result.unwrap(), expected["result"], "{}", case["id"]);

            continue;
        }

        let Err(Error::Api(error)) = result else {
            panic!("{} should fail with an API error", case["id"]);
        };
        let expected = &expected["error"];

        assert_eq!(expected["kind"], "api", "{}", case["id"]);
        assert_eq!(error.code(), expected["code"].as_i64().unwrap(), "{}", case["id"]);
        assert_eq!(error.description(), text(expected, "description"), "{}", case["id"]);
        assert_eq!(error.to_string(), text(expected, "message"), "{}", case["id"]);
        assert_eq!(error.is_rate_limit(), expected["rate_limit"], "{}", case["id"]);
        assert_eq!(error.is_bot_blocked(), expected["bot_blocked"], "{}", case["id"]);
        assert_eq!(error.is_bad_request(), expected["bad_request"], "{}", case["id"]);
    }
}

#[test]
fn chat_id_resolution() {
    for case in cases("chat_id_resolution") {
        let mut settings = BotConfig::new(token());

        if let Some(default) = case["config_chat_id"].as_str() {
            settings.chat_id = Some(ChatId::parse(default));
        }

        let bot = TelegramBot::new(settings).unwrap();
        let message = match &case["message_to"] {
            Value::Null => TelegramMessage::create("x"),
            to => TelegramMessage::create("x").to(match to {
                Value::String(name) => ChatId::Username(name.clone()),
                other => chat_id(other),
            }),
        };

        let resolved = bot.resolve_chat_id(case["route"].as_str(), &message);

        match case["expected_error"].as_str() {
            Some("missing_chat_id") => assert!(
                matches!(
                    resolved,
                    Err(Error::Channel(laravel_telegram::ChannelError::MissingChatId))
                ),
                "{}",
                case["id"]
            ),
            Some(other) => panic!("unknown error kind [{other}]"),
            None => assert_eq!(
                resolved.unwrap().to_string(),
                text(&case, "expected_chat_id"),
                "{}",
                case["id"]
            ),
        }
    }
}
