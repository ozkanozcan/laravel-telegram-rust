//! The Laravel Rust webhook handler, driven through the framework's test client.
#![cfg(feature = "laravel")]

use std::fmt::{self, Write as _};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use laravel::foundation::ApplicationBuilder;
use laravel::http::{HeaderMap, HeaderValue, Method, Request, Response};
use laravel::testing::prelude::*;
use laravel_telegram::{
    BotConfig, TelegramBot, TelegramServiceProvider, TelegramWebhook, TelegramWebhookConfig, Update, UpdateKind,
};
use serde_json::json;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

const SECRET: &str = "s3cr3t_Token-1";
const HEADER: &str = "X-Telegram-Bot-Api-Secret-Token";

/// Updates the handlers saw, as `(update_id, kind, chat_id)`.
static SEEN: Mutex<Vec<(i64, UpdateKind, Option<i64>)>> = Mutex::new(Vec::new());

fn fixture(name: &str) -> String {
    let fixtures: serde_json::Value = serde_json::from_str(include_str!("../fixtures/webhook-updates.json")).unwrap();

    fixtures[name]["update"].to_string()
}

fn seen(update_id: i64) -> Option<(UpdateKind, Option<i64>)> {
    SEEN.lock()
        .unwrap()
        .iter()
        .find(|(id, _, _)| *id == update_id)
        .map(|(_, kind, chat)| (*kind, *chat))
}

async fn record(update: Update) -> laravel::Result<()> {
    SEEN.lock()
        .unwrap()
        .push((update.update_id, update.kind(), update.chat_id()));

    Ok(())
}

async fn telegram(request: Request) -> Response {
    TelegramWebhook::from_config().handle(&request, record).await
}

async fn failing(request: Request) -> Response {
    TelegramWebhook::from_config()
        .handle(&request, async |_update: Update| {
            Err(laravel::abort_with(503, "database unavailable"))
        })
        .await
}

async fn small(request: Request) -> Response {
    TelegramWebhook::new(SECRET)
        .max_body_bytes(16)
        .handle(&request, record)
        .await
}

/// The webhook of the Laravel app this crate was written for: a wrong secret is a 403 with a JSON
/// message, and once the secret is right the answer is always 200 `{"ok":true}`.
fn lenient(secret: &str) -> TelegramWebhook {
    TelegramWebhook::new(secret)
        .invalid_secret_status(403)
        .invalid_secret_json(json!({ "message": "Forbidden" }))
        .acknowledge_failures(true)
        .ok_json(json!({ "ok": true }))
}

async fn forbidden(request: Request) -> Response {
    lenient(SECRET).handle(&request, record).await
}

async fn lenient_failing(request: Request) -> Response {
    lenient(SECRET)
        .handle(&request, async |update: Update| {
            record(update).await?;

            Err(laravel::abort_with(503, "database unavailable"))
        })
        .await
}

async fn lenient_small(request: Request) -> Response {
    lenient(SECRET).max_body_bytes(16).handle(&request, record).await
}

async fn raw(method: Method, headers: HeaderMap, body: String) -> Response {
    TelegramWebhook::new(SECRET)
        .handle_raw(&method, &headers, body.as_bytes(), record)
        .await
}

async fn raw_lenient(method: Method, headers: HeaderMap, body: String) -> Response {
    lenient(SECRET)
        .handle_raw(&method, &headers, body.as_bytes(), async |update: Update| {
            record(update).await?;

            Err(laravel::abort_with(503, "database unavailable"))
        })
        .await
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TelegramServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.any("/telegram/webhook", telegram);
                route.post("/telegram/failing", failing);
                route.post("/telegram/small", small);
                route.post("/telegram/forbidden", forbidden);
                route.post("/telegram/lenient", lenient_failing);
                route.post("/telegram/lenient-small", lenient_small);
                route.post("/telegram/raw", raw);
                route.post("/telegram/raw-lenient", raw_lenient);
                route.any("/telegram/raw-any", raw);
            });
        })
}

fn create() -> Application {
    configure().with_env("TELEGRAM_WEBHOOK_SECRET", SECRET).create()
}

fn without_secret() -> Application {
    configure().with_env("TELEGRAM_WEBHOOK_SECRET", "").create()
}

#[laravel::test(app = create)]
async fn the_secret_is_read_from_the_environment(app: Application) {
    let section = app.config().section::<TelegramWebhookConfig>().clone();

    assert_eq!(section.secret, SECRET);
    assert!(!format!("{section:?}").contains(SECRET));
}

#[laravel::test(app = create)]
async fn a_valid_update_reaches_the_handler(app: Application) {
    app.post("/telegram/webhook")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("message"))
        .await
        .assert_status(200);

    assert_eq!(seen(10_000_001), Some((UpdateKind::Message, Some(123_456_789))));
}

#[laravel::test(app = create)]
async fn a_callback_query_reaches_the_handler(app: Application) {
    app.post("/telegram/webhook")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("callback_query"))
        .await
        .assert_status(200);

    assert_eq!(seen(10_000_005), Some((UpdateKind::CallbackQuery, Some(123_456_789))));
}

#[laravel::test(app = create)]
async fn other_methods_get_405(app: Application) {
    let response = app.get("/telegram/webhook").header(HEADER, SECRET).await;

    response.assert_status(405);
    assert_eq!(response.header("allow"), Some("POST"));
}

#[laravel::test(app = create)]
async fn a_wrong_or_missing_secret_gets_401(app: Application) {
    app.post("/telegram/webhook")
        .header(HEADER, "wrong")
        .header("content-type", "application/json")
        .body(fixture("edited_message"))
        .await
        .assert_status(401);

    app.post("/telegram/webhook")
        .header("content-type", "application/json")
        .body(fixture("edited_message"))
        .await
        .assert_status(401);

    assert_eq!(seen(10_000_002), None);
}

#[laravel::test(app = without_secret)]
async fn an_empty_configured_secret_refuses_every_request(app: Application) {
    app.post("/telegram/webhook")
        .header(HEADER, "")
        .header("content-type", "application/json")
        .body(fixture("channel_post"))
        .await
        .assert_status(500);

    assert_eq!(seen(10_000_003), None);
}

#[laravel::test(app = create)]
async fn a_body_that_is_not_an_update_gets_400(app: Application) {
    app.post("/telegram/webhook")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body("{not json")
        .await
        .assert_status(400);

    app.post("/telegram/webhook")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(r#"{"message":{}}"#)
        .await
        .assert_status(400);
}

#[laravel::test(app = create)]
async fn a_body_over_the_limit_gets_413(app: Application) {
    app.post("/telegram/small")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("my_chat_member"))
        .await
        .assert_status(413);

    assert_eq!(seen(10_000_007), None);
}

#[laravel::test(app = create)]
async fn a_handler_error_gets_500_so_telegram_retries(app: Application) {
    app.post("/telegram/failing")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("unknown"))
        .await
        .assert_status(500);
}

#[laravel::test(app = create)]
async fn the_defaults_keep_401_and_a_plain_body(app: Application) {
    let response = app
        .post("/telegram/webhook")
        .header(HEADER, "wrong")
        .header("content-type", "application/json")
        .body(fixture("message"))
        .await;

    response.assert_status(401);
    assert_eq!(response.text(), "unauthorized");
}

#[laravel::test(app = create)]
async fn a_wrong_secret_can_answer_another_status_with_a_json_body(app: Application) {
    for secret in [Some("wrong"), None] {
        let mut request = app
            .post("/telegram/forbidden")
            .header("content-type", "application/json");

        if let Some(secret) = secret {
            request = request.header(HEADER, secret);
        }

        let response = request.body(fixture("edited_message")).await;

        response.assert_status(403);
        response.assert_exact_json(json!({ "message": "Forbidden" }));
    }

    assert_eq!(seen(10_000_002), None);
}

#[laravel::test(app = create)]
async fn a_right_secret_always_gets_200_in_the_acknowledging_mode(app: Application) {
    // A failing callback: logged, not retried by Telegram.
    let response = app
        .post("/telegram/lenient")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("chat_join_request"))
        .await;

    response.assert_status(200);
    response.assert_exact_json(json!({ "ok": true }));
    assert_eq!(
        seen(10_000_010).map(|(kind, _)| kind),
        Some(UpdateKind::ChatJoinRequest)
    );

    // A body that is JSON but not an update.
    app.post("/telegram/forbidden")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(r#"{"message":{}}"#)
        .await
        .assert_status(200);

    // The secret is still checked first.
    app.post("/telegram/lenient")
        .header(HEADER, "wrong")
        .header("content-type", "application/json")
        .body(fixture("chat_join_request"))
        .await
        .assert_status(403);

    // The method is still checked.
    app.get("/telegram/raw-any")
        .header(HEADER, SECRET)
        .await
        .assert_status(405);
}

#[laravel::test(app = create)]
async fn a_body_over_the_limit_is_acknowledged_in_the_acknowledging_mode(app: Application) {
    let response = app
        .post("/telegram/lenient-small")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("my_chat_member"))
        .await;

    response.assert_status(200);
    response.assert_exact_json(json!({ "ok": true }));
    assert_eq!(seen(10_000_007), None);
}

#[laravel::test(app = create)]
async fn the_raw_handler_checks_the_secret_before_it_parses_the_body(app: Application) {
    // Not JSON, wrong secret: the secret wins (a `Request` handler would get the framework's 400).
    app.post("/telegram/raw")
        .header(HEADER, "wrong")
        .header("content-type", "application/json")
        .body("{not json")
        .await
        .assert_status(401);

    app.post("/telegram/raw-lenient")
        .header(HEADER, "wrong")
        .header("content-type", "application/json")
        .body("{not json")
        .await
        .assert_status(403)
        .assert_exact_json(json!({ "message": "Forbidden" }));

    app.post("/telegram/raw-lenient")
        .header("content-type", "application/json")
        .body("{not json")
        .await
        .assert_status(403);
}

#[laravel::test(app = create)]
async fn the_raw_handler_answers_a_broken_body_by_mode(app: Application) {
    // Default mode: unchanged.
    app.post("/telegram/raw")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body("{not json")
        .await
        .assert_status(400);

    // Acknowledging mode: 200 with the configured body, however broken the body is.
    for body in ["{not json", "", "[]", "null", r#"{"update_id":0}"#] {
        let response = app
            .post("/telegram/raw-lenient")
            .header(HEADER, SECRET)
            .header("content-type", "application/json")
            .body(body)
            .await;

        response.assert_status(200);
        response.assert_exact_json(json!({ "ok": true }));
    }
}

#[laravel::test(app = create)]
async fn the_raw_handler_runs_the_callback_like_the_request_handler(app: Application) {
    app.post("/telegram/raw")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("edited_channel_post"))
        .await
        .assert_status(200);

    assert_eq!(
        seen(10_000_004).map(|(kind, _)| kind),
        Some(UpdateKind::EditedChannelPost)
    );

    app.post("/telegram/raw-lenient")
        .header(HEADER, SECRET)
        .header("content-type", "application/json")
        .body(fixture("poll"))
        .await
        .assert_status(200);

    assert_eq!(seen(10_000_008).map(|(kind, _)| kind), Some(UpdateKind::Poll));
}

#[laravel::test(app = create)]
async fn an_unconfigured_secret_stays_a_500_whatever_the_settings(app: Application) {
    let response = TelegramWebhook::new("")
        .invalid_secret_status(403)
        .acknowledge_failures(true)
        .handle_raw(&Method::POST, &HeaderMap::new(), b"{}", record)
        .await;

    assert_eq!(response.status().as_u16(), 500);
    drop(app);
}

#[test]
fn invalid_secret_statuses_outside_4xx_and_5xx_are_ignored() {
    // `Response` is only inspected through its status, so no app is needed.
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();

    for (status, expected) in [(403, 403), (200, 401), (302, 401), (99, 401), (1000, 401), (503, 503)] {
        let response = runtime.block_on(async {
            TelegramWebhook::new(SECRET)
                .invalid_secret_status(status)
                .handle_raw(&Method::POST, &HeaderMap::new(), b"{}", record)
                .await
        });

        assert_eq!(response.status().as_u16(), expected, "status {status}");
    }
}

/// Collects every tracing event of the current thread as text.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<String>>>);

struct Fields(String);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let _ = write!(self.0, "{}={value:?} ", field.name());
    }
}

impl Subscriber for Capture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        self.0
            .lock()
            .unwrap()
            .push(format!("{} {}", event.metadata().level(), fields.0));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

fn headers(secret: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();

    headers.insert(
        "x-telegram-bot-api-secret-token",
        HeaderValue::from_str(secret).unwrap(),
    );

    headers
}

#[tokio::test(flavor = "current_thread")]
async fn failures_are_logged_without_the_secret_or_the_bot_token() {
    const BOT_TOKEN: &str = "123456:ABC-bot-token-DEF";

    let capture = Capture::default();
    let _guard = tracing::subscriber::set_default(capture.clone());
    let webhook = lenient(SECRET);
    let good = headers(SECRET);

    // The callback talks to Telegram (nobody listens there) and fails with the transport error.
    let response = webhook
        .handle_raw(
            &Method::POST,
            &good,
            fixture("message").as_bytes(),
            async |_update: Update| {
                let bot = TelegramBot::new(
                    BotConfig::new(BOT_TOKEN)
                        .api_url("http://127.0.0.1:1/bot")
                        .retry(0, Duration::ZERO),
                )
                .unwrap();

                bot.send_message(1, "hi")
                    .await
                    .map(drop)
                    .map_err(|error| laravel::abort_with(500, error.to_string()))
            },
        )
        .await;
    assert_eq!(response.status().as_u16(), 200);

    // A body that is not an update, and an oversize one.
    for body in ["{not json".to_owned(), "x".repeat(2 << 20)] {
        let response = webhook.handle_raw(&Method::POST, &good, body.as_bytes(), record).await;
        assert_eq!(response.status().as_u16(), 200);
    }

    // A wrong secret token: nothing about it may reach the log.
    let response = webhook
        .handle_raw(&Method::POST, &headers("guess-of-the-secret"), b"{}", record)
        .await;
    assert_eq!(response.status().as_u16(), 403);

    let logged = capture.0.lock().unwrap().join("\n");

    assert!(logged.contains("Webhook update handler failed"), "{logged}");
    assert!(logged.contains("Webhook body refused"), "{logged}");
    assert!(logged.contains("update_id=10000001"), "{logged}");

    for secret in [SECRET, BOT_TOKEN, "ABC-bot-token", "guess-of-the-secret"] {
        assert!(!logged.contains(secret), "{secret} leaked into the log: {logged}");
    }
}
