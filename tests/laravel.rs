//! The Laravel Rust integration: provider, config section, container, channel and `telegram:test`.
#![cfg(feature = "laravel")]

use std::sync::Arc;

use laravel::foundation::ApplicationBuilder;
use laravel::notification;
use laravel::notification::Receives;
use laravel::testing::prelude::*;
use laravel_telegram::{ParseMode, Telegram, TelegramBot, TelegramConfig, TelegramMessage, TelegramServiceProvider};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "test_token_123";

struct User {
    name: &'static str,
    chat: Option<&'static str>,
}

impl Receives<Telegram> for User {
    fn route(&self) -> Option<String> {
        self.chat.map(str::to_owned)
    }
}

struct Deployed {
    host: &'static str,
}

#[notification]
impl Deployed {
    #[via(Telegram)]
    fn telegram(&self, user: &User) -> TelegramMessage {
        TelegramMessage::create(format!("<b>{}</b>: {} deployed", user.name, self.host))
            .button("Open", "https://example.com")
    }
}

struct Overridden;

#[notification]
impl Overridden {
    #[via(Telegram)]
    fn telegram(&self, _user: &User) -> TelegramMessage {
        TelegramMessage::create("Hi").to(111_111_111_i64)
    }
}

struct Empty;

#[notification]
impl Empty {
    #[via(Telegram)]
    fn telegram(&self, _user: &User) -> TelegramMessage {
        TelegramMessage::new()
    }
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TelegramServiceProvider);
        })
        .with_envs([
            ("TELEGRAM_BOT_TOKEN", TOKEN),
            ("TELEGRAM_RETRY_TIMES", "0"),
            ("TELEGRAM_RETRY_SLEEP_MS", "0"),
        ])
}

fn mocked(server: &MockServer) -> ApplicationBuilder {
    configure().with_env("TELEGRAM_API_URL", format!("{}/bot", server.uri()))
}

fn ok(result: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": result }))
}

#[laravel::test(app = create)]
async fn the_bot_is_resolved_from_the_container(app: Application) -> laravel::Result<()> {
    let bot = app.resolve::<TelegramBot>().await;

    assert_eq!(bot.config().token, TOKEN);

    Ok(())
}

fn create() -> Application {
    configure().create()
}

#[laravel::test(app = create)]
async fn the_bot_is_a_singleton(app: Application) -> laravel::Result<()> {
    let first: Arc<TelegramBot> = app.resolve::<TelegramBot>().await.into();
    let second: Arc<TelegramBot> = app.resolve::<TelegramBot>().await.into();

    assert!(Arc::ptr_eq(&first, &second));

    Ok(())
}

#[laravel::test]
async fn the_config_section_reads_the_php_environment_variables() {
    let app = configure()
        .with_envs([
            ("TELEGRAM_CHAT_ID", "-1001234"),
            ("TELEGRAM_PARSE_MODE", "MarkdownV2"),
            ("TELEGRAM_DISABLE_PREVIEW", "true"),
            ("TELEGRAM_DISABLE_NOTIFICATION", "true"),
            ("TELEGRAM_API_URL", "https://mirror.example/bot"),
            ("TELEGRAM_TIMEOUT", "5"),
            ("TELEGRAM_CONNECT_TIMEOUT", "2"),
            ("TELEGRAM_RETRY_TIMES", "7"),
            ("TELEGRAM_RETRY_SLEEP_MS", "250"),
            ("TELEGRAM_LOGGING", "true"),
        ])
        .create();

    let section = app.config().section::<TelegramConfig>().clone();
    let settings = section.bot_config();

    assert_eq!(section.token, TOKEN);
    assert_eq!(
        settings.chat_id.map(|chat| chat.to_string()).as_deref(),
        Some("-1001234")
    );
    assert_eq!(settings.parse_mode, Some(ParseMode::MarkdownV2));
    assert!(settings.disable_web_page_preview);
    assert!(settings.disable_notification);
    assert_eq!(settings.api_url, "https://mirror.example/bot");
    assert_eq!(settings.timeout.as_secs(), 5);
    assert_eq!(settings.connect_timeout.as_secs(), 2);
    assert_eq!(settings.retry_times, 7);
    assert_eq!(settings.retry_sleep.as_millis(), 250);
    assert!(settings.logging);
    assert!(!format!("{section:?}").contains(TOKEN));
}

#[laravel::test]
async fn the_config_section_has_the_php_defaults() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TelegramServiceProvider);
        })
        .create();

    let settings = app.config().section::<TelegramConfig>().bot_config();

    assert_eq!(settings.token, "");
    assert_eq!(settings.chat_id, None);
    assert_eq!(settings.parse_mode, Some(ParseMode::Html));
    assert_eq!(settings.api_url, "https://api.telegram.org/bot");
    assert_eq!(settings.timeout.as_secs(), 30);
    assert_eq!(settings.connect_timeout.as_secs(), 10);
    assert_eq!(settings.retry_times, 3);
    assert_eq!(settings.retry_sleep.as_millis(), 1000);
    assert!(settings.proxy.is_none());
    assert!(!settings.logging);
}

#[laravel::test(app = create)]
async fn the_channel_sends_the_notification_message_to_the_notifiable(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = notification::fake();
    let user = User {
        name: "Taylor",
        chat: Some("987654321"),
    };

    notification::to(&user).send(Deployed { host: "web-1" }).await?;

    fake.assert_sent_to::<Deployed>(&user);
    fake.assert_sent_to_where::<Deployed>(&user, |sent| {
        sent.message::<Telegram>().is_some_and(|message| {
            message.get_text() == Some("<b>Taylor</b>: web-1 deployed") && message.get_inline_keyboard().len() == 1
        })
    });

    Ok(())
}

#[laravel::test(app = create)]
async fn a_notifiable_without_a_route_is_skipped(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = notification::fake();
    let user = User {
        name: "Taylor",
        chat: None,
    };

    notification::to(&user).send(Deployed { host: "web-1" }).await?;

    fake.assert_nothing_sent();

    Ok(())
}

async fn send_through_the_channel(
    app: &Application,
    user: &User,
    result: impl AsyncFnOnce(&User) -> laravel::Result<()>,
) -> laravel::Result<()> {
    app.scope(async || result(user).await).await
}

async fn first_body(server: &MockServer) -> Value {
    let requests = server.received_requests().await.unwrap_or_default();

    requests
        .first()
        .and_then(|request| serde_json::from_slice(&request.body).ok())
        .unwrap_or_default()
}

#[laravel::test]
async fn a_real_send_posts_to_the_notifiable_chat() -> laravel::Result<()> {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendMessage")))
        .respond_with(ok(json!({ "message_id": 1 })))
        .expect(1)
        .mount(&server)
        .await;

    let app = mocked(&server).create();
    let user = User {
        name: "Taylor",
        chat: Some("987654321"),
    };

    send_through_the_channel(&app, &user, async |user| {
        notification::to(user).send(Deployed { host: "web-1" }).await
    })
    .await?;

    let body = first_body(&server).await;

    assert_eq!(body["chat_id"], 987_654_321);
    assert_eq!(body["text"], "<b>Taylor</b>: web-1 deployed");
    assert_eq!(body["parse_mode"], "HTML");
    assert_eq!(
        body["reply_markup"]["inline_keyboard"][0][0]["url"],
        "https://example.com"
    );

    Ok(())
}

#[laravel::test]
async fn the_message_chat_override_wins_over_the_route() -> laravel::Result<()> {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({ "message_id": 2 })))
        .mount(&server)
        .await;

    let app = mocked(&server).create();
    let user = User {
        name: "Taylor",
        chat: Some("987654321"),
    };

    send_through_the_channel(&app, &user, async |user| notification::to(user).send(Overridden).await).await?;

    assert_eq!(first_body(&server).await["chat_id"], 111_111_111);

    Ok(())
}

#[laravel::test]
async fn the_default_route_uses_the_configured_chat() -> laravel::Result<()> {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({})))
        .mount(&server)
        .await;

    let app = mocked(&server).with_env("TELEGRAM_CHAT_ID", "@ops").create();
    let user = User {
        name: "Taylor",
        chat: Some(Telegram::DEFAULT_ROUTE),
    };

    send_through_the_channel(&app, &user, async |user| {
        notification::to(user).send(Deployed { host: "web-1" }).await
    })
    .await?;

    assert_eq!(first_body(&server).await["chat_id"], "@ops");

    Ok(())
}

#[laravel::test]
async fn sending_without_any_chat_fails_before_calling_telegram() {
    let server = MockServer::start().await;
    let app = mocked(&server).create();
    let user = User {
        name: "Taylor",
        chat: Some(Telegram::DEFAULT_ROUTE),
    };

    let result = send_through_the_channel(&app, &user, async |user| {
        notification::to(user).send(Deployed { host: "web-1" }).await
    })
    .await;

    assert!(result.is_err_and(|error| error.to_string().contains("chat_id")));
    assert!(server.received_requests().await.unwrap_or_default().is_empty());
}

#[laravel::test]
async fn a_message_without_text_is_refused_where_it_is_built() {
    let app = configure().create();
    let user = User {
        name: "Taylor",
        chat: Some("1"),
    };

    let result = send_through_the_channel(&app, &user, async |user| notification::to(user).send(Empty).await).await;

    assert!(result.is_err_and(|error| error.to_string().contains("needs text")));
}

#[laravel::test]
async fn the_test_command_reports_the_bot_and_sends_a_message() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getMe")))
        .respond_with(ok(
            json!({ "id": 42, "is_bot": true, "first_name": "Notifier", "username": "notifier_bot" }),
        ))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendMessage")))
        .respond_with(ok(json!({ "message_id": 1 })))
        .mount(&server)
        .await;

    let app = mocked(&server).with_env("TELEGRAM_CHAT_ID", "555").create();

    app.command("telegram:test --message=hello")
        .await
        .assert_successful()
        .assert_output_contains("@notifier_bot")
        .assert_error_output_contains("[555] successfully");

    let requests = server.received_requests().await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&requests[1].body).unwrap_or_default();

    assert_eq!(body["chat_id"], 555);
    assert_eq!(body["text"], "hello");
}

#[laravel::test]
async fn the_test_command_accepts_a_chat_id_option() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({ "id": 1, "first_name": "B" })))
        .mount(&server)
        .await;

    let app = mocked(&server).create();

    app.command("telegram:test --chat_id=@channel")
        .await
        .assert_successful()
        .assert_error_output_contains("[@channel] successfully");
}

#[laravel::test]
async fn the_test_command_skips_sending_without_a_chat() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ok(json!({ "id": 1, "first_name": "B" })))
        .mount(&server)
        .await;

    let app = mocked(&server).create();

    app.command("telegram:test")
        .await
        .assert_successful()
        .assert_error_output_contains("No chat_id provided");

    assert_eq!(server.received_requests().await.unwrap_or_default().len(), 1);
}

#[laravel::test]
async fn the_test_command_fails_when_telegram_rejects_the_token() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "ok": false, "error_code": 401, "description": "Unauthorized",
        })))
        .mount(&server)
        .await;

    let app = mocked(&server).create();

    app.command("telegram:test")
        .await
        .assert_failed()
        .assert_error_output_contains("Could not connect to Telegram API");
}

#[laravel::test]
async fn the_test_command_fails_when_the_message_is_refused() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getMe")))
        .respond_with(ok(json!({ "id": 1, "first_name": "B" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendMessage")))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "ok": false, "error_code": 400, "description": "Bad Request: chat not found",
        })))
        .mount(&server)
        .await;

    let app = mocked(&server).with_env("TELEGRAM_CHAT_ID", "1").create();

    app.command("telegram:test")
        .await
        .assert_failed()
        .assert_error_output_contains("Failed to send test message");
}
