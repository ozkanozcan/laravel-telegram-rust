//! The Laravel Rust side of the bot SDK and the new channel features: several bots from the
//! environment, the webhook route per bot, commands, events, on-demand notifications, every
//! message type through the channel, and the `telegram:webhook` and `telegram:poll` commands.
#![cfg(feature = "laravel")]

use std::sync::Mutex;

use laravel::event::Event;
use laravel::foundation::ApplicationBuilder;
use laravel::notification;
use laravel::notification::Receives;
use laravel::testing::prelude::*;
use laravel_telegram::commands::command;
use laravel_telegram::{
    BotsManager, Telegram, TelegramBot, TelegramBotsConfig, TelegramFile, TelegramMessage, TelegramNotificationFailed,
    TelegramPoll, TelegramRoute, TelegramServiceProvider, TelegramUpdateReceived, TelegramWebhook,
};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const HEADER: &str = "X-Telegram-Bot-Api-Secret-Token";

/// `(bot, update_id)` of every `TelegramUpdateReceived` event.
static UPDATES: Mutex<Vec<(String, i64)>> = Mutex::new(Vec::new());

/// `(to, method, error, code)` of one `TelegramNotificationFailed` event.
type Failure = (Option<String>, String, String, Option<i64>);

/// Every `TelegramNotificationFailed` event.
static FAILURES: Mutex<Vec<Failure>> = Mutex::new(Vec::new());

async fn record_update(event: Event<TelegramUpdateReceived>) {
    UPDATES
        .lock()
        .unwrap()
        .push((event.bot.clone(), event.update.update_id));
}

async fn record_failure(event: Event<TelegramNotificationFailed>) {
    FAILURES.lock().unwrap().push((
        event.to.clone(),
        event.method.to_owned(),
        event.error.clone(),
        event.code,
    ));
}

fn configure(api: &str) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(TelegramServiceProvider);
        })
        .with_envs([
            ("TELEGRAM_BOT_TOKEN", "111:main"),
            ("TELEGRAM_DEFAULT_BOT", "main"),
            ("TELEGRAM_WEBHOOK_SECRET", "main-secret"),
            ("TELEGRAM_WEBHOOK_URL", "https://example.com/api/telegram/main/webhook"),
            ("TELEGRAM_BOTS", "support, sales-team"),
            ("TELEGRAM_SUPPORT_TOKEN", "222:support"),
            ("TELEGRAM_SUPPORT_CHAT_ID", "-500"),
            ("TELEGRAM_SUPPORT_WEBHOOK_SECRET", "support-secret"),
            ("TELEGRAM_SUPPORT_COMMANDS", "ops"),
            ("TELEGRAM_SALES_TEAM_TOKEN", "333:sales"),
            ("TELEGRAM_RETRY_TIMES", "0"),
            ("TELEGRAM_API_URL", api),
        ])
        .with_config(|config, _| {
            let bots = config.section_mut::<TelegramBotsConfig>();

            bots.registry
                .shared(
                    "ping",
                    command("ping")
                        .aliases(["p"])
                        .description("Answer pong")
                        .pattern("{times?: \\d+}")
                        .handle(async |context| {
                            let times = context.argument("times").unwrap_or("1").to_owned();
                            context.reply(format!("pong x{times}")).await?;

                            Ok(())
                        }),
                )
                .group("ops", ["ping"]);
        })
        .with_events(|events, _| {
            events.listen(record_update);
            events.listen(record_failure);
        })
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.post("/telegram/{bot}/webhook", TelegramWebhook::route);
                route.post("/telegram/webhook", TelegramWebhook::route);
                route.post("/support-only", support_only);
            });
        })
}

async fn support_only(request: laravel::http::Request) -> laravel::http::Response {
    TelegramWebhook::for_bot("support")
        .handle(&request, async |_update| Ok(()))
        .await
}

fn create() -> Application {
    configure("http://127.0.0.1:9").create()
}

fn ok(result: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": result }))
}

fn command_update(id: i64, text: &str) -> String {
    let length = text.split(' ').next().unwrap_or_default().encode_utf16().count();
    let entities = if text.starts_with('/') {
        json!([{ "type": "bot_command", "offset": 0, "length": length }])
    } else {
        json!([])
    };

    json!({
        "update_id": id,
        "message": {
            "message_id": 1, "date": 1, "chat": { "id": 31, "type": "private" }, "text": text, "entities": entities,
        },
    })
    .to_string()
}

async fn bodies(server: &MockServer) -> Vec<(String, Value)> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|request| {
            (
                request.url.path().to_owned(),
                serde_json::from_slice(&request.body).unwrap_or_default(),
            )
        })
        .collect()
}

#[laravel::test(app = create)]
async fn bots_are_read_from_the_environment(app: Application) {
    let bots = app.resolve::<BotsManager>().await;

    assert_eq!(bots.default_name(), "main");
    assert_eq!(bots.names().collect::<Vec<_>>(), ["main", "sales-team", "support"]);
    assert_eq!(bots.default_bot().config().token, "111:main");
    assert_eq!(bots.bot("support").unwrap().config().token, "222:support");
    assert_eq!(bots.bot("sales-team").unwrap().config().token, "333:sales");
    assert_eq!(
        bots.bot("support")
            .unwrap()
            .config()
            .chat_id
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("-500")
    );
    assert_eq!(
        bots.settings("main").unwrap().webhook_url.as_deref(),
        Some("https://example.com/api/telegram/main/webhook")
    );
    assert_eq!(
        bots.commands("support").unwrap().names().collect::<Vec<_>>(),
        ["help", "ping"]
    );
    assert_eq!(bots.commands("main").unwrap().names().collect::<Vec<_>>(), ["help"]);

    let section = app.config().section::<TelegramBotsConfig>().clone();
    let debug = format!("{section:?}");
    assert!(!debug.contains("222:support") && !debug.contains("support-secret"));

    // The default `TelegramBot` singleton is the default bot.
    assert_eq!(app.resolve::<TelegramBot>().await.config().token, "111:main");
}

#[laravel::test(app = create)]
async fn the_route_checks_the_secret_of_each_bot(app: Application) {
    let body = command_update(5001, "hello");

    app.post("/telegram/support/webhook")
        .header(HEADER, "support-secret")
        .header("content-type", "application/json")
        .body(body.clone())
        .await
        .assert_status(200);

    app.post("/telegram/support/webhook")
        .header(HEADER, "main-secret")
        .header("content-type", "application/json")
        .body(body.clone())
        .await
        .assert_status(401);

    app.post("/telegram/main/webhook")
        .header(HEADER, "main-secret")
        .header("content-type", "application/json")
        .body(command_update(5002, "hello"))
        .await
        .assert_status(200);

    app.post("/telegram/webhook")
        .header(HEADER, "main-secret")
        .header("content-type", "application/json")
        .body(command_update(5003, "hello"))
        .await
        .assert_status(200);

    // A bot without a secret refuses every request.
    app.post("/telegram/sales-team/webhook")
        .header(HEADER, "")
        .header("content-type", "application/json")
        .body(body.clone())
        .await
        .assert_status(500);

    app.post("/telegram/ghost/webhook")
        .header(HEADER, "main-secret")
        .header("content-type", "application/json")
        .body(body)
        .await
        .assert_status(404);

    let seen = UPDATES.lock().unwrap().clone();
    assert!(seen.contains(&("support".to_owned(), 5001)));
    assert!(seen.contains(&("main".to_owned(), 5002)));
    assert!(seen.contains(&("main".to_owned(), 5003)));
}

#[laravel::test(app = create)]
async fn for_bot_uses_that_bots_secret(app: Application) {
    app.post("/support-only")
        .header(HEADER, "support-secret")
        .header("content-type", "application/json")
        .body(command_update(5101, "hi"))
        .await
        .assert_status(200);

    app.post("/support-only")
        .header(HEADER, "main-secret")
        .header("content-type", "application/json")
        .body(command_update(5102, "hi"))
        .await
        .assert_status(401);
}

#[laravel::test]
async fn the_route_runs_the_commands_of_the_bot() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ok(json!({ "message_id": 1 })))
        .mount(&server)
        .await;

    let app = configure(&server.uri()).create();

    app.post("/telegram/support/webhook")
        .header(HEADER, "support-secret")
        .header("content-type", "application/json")
        .body(command_update(5201, "/p 3"))
        .await
        .assert_status(200);

    app.post("/telegram/main/webhook")
        .header(HEADER, "main-secret")
        .header("content-type", "application/json")
        .body(command_update(5202, "/ping"))
        .await
        .assert_status(200);

    let sent = bodies(&server).await;

    assert_eq!(sent[0].0, "/bot222:support/sendMessage");
    assert_eq!(sent[0].1["text"], "pong x3");
    assert_eq!(sent[0].1["chat_id"], 31);
    // The main bot has no `/ping`, so `/help` answers it.
    assert_eq!(sent[1].0, "/bot111:main/sendMessage");
    assert_eq!(sent[1].1["text"], "/help - Get a list of available commands\n");
}

#[laravel::test]
async fn a_failing_command_answers_500() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "ok": false, "error_code": 400, "description": "Bad Request: chat not found",
        })))
        .mount(&server)
        .await;

    let app = configure(&server.uri()).create();

    app.post("/telegram/support/webhook")
        .header(HEADER, "support-secret")
        .header("content-type", "application/json")
        .body(command_update(5301, "/ping"))
        .await
        .assert_status(500);
}

struct Member {
    chat: Option<&'static str>,
}

impl Receives<Telegram> for Member {
    fn route(&self) -> Option<String> {
        self.chat.map(str::to_owned)
    }
}

struct Report;

#[notification]
impl Report {
    #[via(Telegram)]
    fn telegram(&self, _member: &Member) -> TelegramFile {
        TelegramFile::create("Monthly report").document("https://example.com/report.pdf")
    }
}

struct Vote;

#[notification]
impl Vote {
    #[via(Telegram)]
    fn telegram(&self, _route: &TelegramRoute) -> TelegramPoll {
        TelegramPoll::create("Ship it?").choices(["Yes", "No"]).bot("support")
    }
}

struct Skipped;

#[notification]
impl Skipped {
    #[via(Telegram)]
    fn telegram(&self, _member: &Member) -> TelegramMessage {
        TelegramMessage::create("never").send_when(false)
    }
}

#[laravel::test(app = create)]
async fn any_message_type_goes_through_the_channel(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = notification::fake();
    let member = Member { chat: Some("42") };

    notification::to(&member).send(Report).await?;

    fake.assert_sent_to_where::<Report>(&member, |sent| {
        sent.message::<Telegram>()
            .is_some_and(|message| message.method() == "sendDocument" && message.get_text() == Some("Monthly report"))
    });

    Ok(())
}

#[laravel::test]
async fn on_demand_notifications_reach_the_named_bot() -> laravel::Result<()> {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ok(json!({ "message_id": 1 })))
        .mount(&server)
        .await;

    let app = configure(&server.uri()).create();

    app.scope(async || notification::to(&TelegramRoute::new(-777_i64)).send(Vote).await)
        .await?;
    app.scope(async || notification::to(&TelegramRoute::default_chat()).send(Vote).await)
        .await?;

    let sent = bodies(&server).await;

    assert_eq!(sent[0].0, "/bot222:support/sendPoll");
    assert_eq!(sent[0].1["chat_id"], -777);
    assert_eq!(sent[0].1["question"], "Ship it?");
    // The default route falls back to the support bot's own chat.
    assert_eq!(sent[1].1["chat_id"], -500);

    Ok(())
}

#[laravel::test]
async fn send_when_false_sends_nothing() -> laravel::Result<()> {
    let server = MockServer::start().await;
    let app = configure(&server.uri()).create();
    let member = Member { chat: Some("42") };

    app.scope(async || notification::to(&member).send(Skipped).await)
        .await?;

    assert!(server.received_requests().await.unwrap_or_default().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_failed_send_dispatches_notification_failed() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "ok": false, "error_code": 403, "description": "Forbidden: bot was blocked by the user",
        })))
        .mount(&server)
        .await;

    let app = configure(&server.uri()).create();
    let member = Member { chat: Some("4242") };

    let result = app.scope(async || notification::to(&member).send(Report).await).await;

    assert!(result.is_err_and(|error| error.to_string().contains("blocked")));

    let failures = FAILURES.lock().unwrap().clone();
    let failure = failures
        .iter()
        .find(|(to, ..)| to.as_deref() == Some("4242"))
        .expect("TelegramNotificationFailed was dispatched");

    assert_eq!(failure.1, "sendDocument");
    assert!(failure.2.contains("bot was blocked"));
    assert_eq!(failure.3, Some(403));
}

#[laravel::test]
async fn the_webhook_command_sets_up_and_shows_webhooks() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/bot111:main/setWebhook"))
        .respond_with(ok(json!(true)))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/bot222:support/getWebhookInfo"))
        .respond_with(ok(
            json!({ "url": "https://example.com/hook", "pending_update_count": 3 }),
        ))
        .mount(&server)
        .await;

    let app = configure(&server.uri()).create();

    app.command("telegram:webhook --setup")
        .await
        .assert_successful()
        .assert_error_output_contains("Your webhook has been set");

    app.command("telegram:webhook support --info")
        .await
        .assert_successful()
        .assert_output_contains("https://example.com/hook")
        .assert_output_contains("Pending Update Count");

    app.command("telegram:webhook ghost --info").await.assert_failed();

    let sent = bodies(&server).await;
    assert_eq!(
        sent[0].1,
        json!({ "url": "https://example.com/api/telegram/main/webhook", "secret_token": "main-secret" })
    );
}

#[laravel::test]
async fn the_webhook_command_asks_before_removing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/bot222:support/deleteWebhook"))
        .respond_with(ok(json!(true)))
        .expect(1)
        .mount(&server)
        .await;

    let app = configure(&server.uri()).create();

    app.command("telegram:webhook support --remove")
        .expects_confirmation("Are you sure you want to remove the webhook for support?", true)
        .await
        .assert_successful()
        .assert_error_output_contains("Webhook removed successfully");
}

#[laravel::test]
async fn the_poll_command_runs_commands_once() {
    let server = MockServer::start().await;
    let update: Value = serde_json::from_str(&command_update(6001, "/ping 2")).unwrap();

    Mock::given(method("POST"))
        .and(path("/bot222:support/getUpdates"))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
            let result = if body.get("offset").is_some() {
                json!([])
            } else {
                json!([update.clone()])
            };

            ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": result }))
        })
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/bot222:support/sendMessage"))
        .respond_with(ok(json!({ "message_id": 1 })))
        .mount(&server)
        .await;

    let app = configure(&server.uri()).create();

    app.command("telegram:poll support --once")
        .await
        .assert_successful()
        .assert_error_output_contains("Processed 1 update(s)");

    let sent = bodies(&server).await;

    assert_eq!(sent[0].1, json!({ "timeout": 0 }));
    assert_eq!(sent[1].1["text"], "pong x2");
    assert_eq!(sent[2].1, json!({ "offset": 6002, "limit": 1 }));
    assert!(UPDATES.lock().unwrap().contains(&("support".to_owned(), 6001)));
}
