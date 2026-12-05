//! Several bots (`BotsManager`): resolution, per-bot webhook secrets, per-bot commands and the
//! message `bot` and `token` overrides.

use std::time::Duration;

use laravel_telegram::commands::command;
use laravel_telegram::webhook::{SECRET_TOKEN_HEADER, WebhookError};
use laravel_telegram::{
    BotConfig, BotSettings, BotsManager, CommandRegistry, TelegramContent, TelegramDice, TelegramMessage,
};
use serde_json::{Value, json};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn config(server: &MockServer, token: &str) -> BotConfig {
    BotConfig::new(token).api_url(server.uri()).retry(0, Duration::ZERO)
}

async fn answering(server: &MockServer) {
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": true })))
        .mount(server)
        .await;
}

fn manager(server: &MockServer) -> BotsManager {
    let mut registry = CommandRegistry::new();
    registry
        .shared(
            "ping",
            command("ping").description("Pong").handle(async |context| {
                context.reply("pong").await?;
                Ok(())
            }),
        )
        .group("ops", ["ping"]);

    BotsManager::builder()
        .default_bot("main")
        .bot(
            "main",
            BotSettings::new(config(server, "111:main"))
                .webhook_secret("main-secret")
                .webhook_url("https://example.com/telegram/main/webhook")
                .allowed_updates(["message"]),
        )
        .bot(
            "support",
            BotSettings::new(config(server, "222:support").chat_id(-500))
                .webhook_secret("support-secret")
                .commands(["ops"]),
        )
        .bot("plain", BotSettings::new(config(server, "333:plain")))
        .commands(registry)
        .build()
        .unwrap()
}

fn update(text: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "update_id": 9,
        "message": {
            "message_id": 1, "date": 1, "chat": { "id": 31, "type": "private" }, "text": text,
            "entities": [{ "type": "bot_command", "offset": 0, "length": text.len() }],
        },
    }))
    .unwrap()
}

#[tokio::test]
async fn bots_are_resolved_by_name_with_a_default() {
    let server = MockServer::start().await;
    let bots = manager(&server);

    assert_eq!(bots.default_name(), "main");
    assert_eq!(bots.default_bot().config().token, "111:main");
    assert_eq!(bots.get(None).unwrap().config().token, "111:main");
    assert_eq!(bots.get(Some("support")).unwrap().config().token, "222:support");
    assert_eq!(bots.names().collect::<Vec<_>>(), ["main", "plain", "support"]);
    assert!(bots.has_bot("plain") && !bots.has_bot("missing"));

    let missing = bots.bot("missing").unwrap_err();
    assert!(missing.to_string().contains("Bot [missing] is not configured"));
}

#[test]
fn a_missing_default_bot_or_unknown_commands_fail_the_build() {
    let unknown_default = BotsManager::builder()
        .default_bot("nope")
        .bot("main", BotSettings::new(BotConfig::new("1:a")))
        .build()
        .unwrap_err();
    let unknown_command = BotsManager::builder()
        .bot("main", BotSettings::new(BotConfig::new("1:a")).commands(["ghost"]))
        .build()
        .unwrap_err();
    let empty = BotsManager::builder().build().unwrap_err();

    assert!(unknown_default.to_string().contains("Bot [nope]"));
    assert!(unknown_command.to_string().contains("[ghost]"));
    assert!(empty.to_string().contains("no Telegram bot"));
}

#[test]
fn each_bot_checks_its_own_webhook_secret() {
    let server_less = BotsManager::builder()
        .bot(
            "main",
            BotSettings::new(BotConfig::new("1:a")).webhook_secret("main-secret"),
        )
        .bot(
            "support",
            BotSettings::new(BotConfig::new("2:b")).webhook_secret("support-secret"),
        )
        .bot("open", BotSettings::new(BotConfig::new("3:c")))
        .build()
        .unwrap();
    let body = update("/ping");

    let main = server_less.verifier("main").unwrap();
    let support = server_less.verifier("support").unwrap();

    assert!(main.verify("POST", Some("main-secret"), &body).is_ok());
    assert_eq!(
        main.verify("POST", Some("support-secret"), &body),
        Err(WebhookError::InvalidSecretToken)
    );
    assert!(support.verify("POST", Some("support-secret"), &body).is_ok());
    assert_eq!(
        support.verify("POST", Some("main-secret"), &body),
        Err(WebhookError::InvalidSecretToken)
    );
    assert_eq!(
        server_less.verifier("open").unwrap().verify("POST", Some(""), &body),
        Err(WebhookError::MissingSecret)
    );
    assert!(server_less.verifier("ghost").is_err());
    assert_eq!(SECRET_TOKEN_HEADER, "X-Telegram-Bot-Api-Secret-Token");
}

#[tokio::test]
async fn each_bot_runs_its_own_commands_with_its_own_token() {
    let server = MockServer::start().await;
    answering(&server).await;
    let bots = manager(&server);
    let update = laravel_telegram::Update::parse(&update("/ping")).unwrap();

    assert_eq!(bots.process_update("support", &update).await.unwrap(), ["ping"]);
    // The main bot has only `/help`, which answers unknown commands.
    assert_eq!(bots.process_update("main", &update).await.unwrap(), ["help"]);

    let requests = server.received_requests().await.unwrap();
    let paths: Vec<&str> = requests.iter().map(|request| request.url.path()).collect();

    assert_eq!(paths, ["/bot222:support/sendMessage", "/bot111:main/sendMessage"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&requests[0].body).unwrap()["text"],
        "pong"
    );
    assert_eq!(
        bots.commands("support").unwrap().names().collect::<Vec<_>>(),
        ["help", "ping"]
    );
}

#[tokio::test]
async fn messages_pick_their_bot_or_token() {
    let server = MockServer::start().await;
    answering(&server).await;
    let bots = manager(&server);

    bots.deliver(Some("1"), TelegramDice::create().into()).await.unwrap();
    bots.deliver(None, TelegramDice::create().bot("support").into())
        .await
        .unwrap();
    bots.deliver(Some("3"), TelegramMessage::create("x").token("999:override").into())
        .await
        .unwrap();

    let missing = bots
        .deliver(Some("1"), TelegramDice::create().bot("ghost").into())
        .await
        .unwrap_err();

    let requests = server.received_requests().await.unwrap();
    let paths: Vec<&str> = requests.iter().map(|request| request.url.path()).collect();

    assert_eq!(
        paths,
        [
            "/bot111:main/sendDice",
            "/bot222:support/sendDice",
            "/bot999:override/sendMessage"
        ]
    );
    // The support bot falls back to its own default chat.
    assert_eq!(
        serde_json::from_slice::<Value>(&requests[1].body).unwrap()["chat_id"],
        -500
    );
    assert!(missing.to_string().contains("Bot [ghost]"));
    assert_eq!(
        bots.resolve_chat(None, &TelegramContent::from(TelegramDice::create().bot("support")))
            .unwrap()
            .to_string(),
        "-500"
    );
}

#[tokio::test]
async fn webhooks_are_set_from_the_bot_settings() {
    let server = MockServer::start().await;
    answering(&server).await;
    let bots = manager(&server);

    bots.set_webhook("main").await.unwrap();
    let without_url = bots.set_webhook("plain").await.unwrap_err();

    let body: Value = serde_json::from_slice(&server.received_requests().await.unwrap()[0].body).unwrap();

    assert_eq!(
        body,
        json!({
            "url": "https://example.com/telegram/main/webhook",
            "secret_token": "main-secret",
            "allowed_updates": ["message"],
        })
    );
    assert!(without_url.to_string().contains("has no webhook URL"));
}
