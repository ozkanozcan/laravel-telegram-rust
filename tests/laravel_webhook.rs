//! The Laravel Rust webhook handler, driven through the framework's test client.
#![cfg(feature = "laravel")]

use std::sync::Mutex;

use laravel::foundation::ApplicationBuilder;
use laravel::http::{Request, Response};
use laravel::testing::prelude::*;
use laravel_telegram::{TelegramServiceProvider, TelegramWebhook, TelegramWebhookConfig, Update, UpdateKind};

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
