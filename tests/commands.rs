//! The command system of the PHP bot SDK: parsing with aliases and arguments, the generated
//! `/help`, registries with shared commands and groups, and long polling.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use laravel_telegram::commands::{BoxFuture, CommandResult, command};
use laravel_telegram::webhook::Update;
use laravel_telegram::{
    BotConfig, Command, CommandBus, CommandContext, CommandError, CommandRegistry, HelpCommand, TelegramBot,
    TelegramUpdates,
};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "test_token_123";

type Seen = Arc<Mutex<Vec<(String, String, Vec<(String, Option<String>)>)>>>;

fn bot(server: &MockServer) -> TelegramBot {
    TelegramBot::new(BotConfig::new(TOKEN).api_url(server.uri()).retry(0, Duration::ZERO)).unwrap()
}

/// A text message update with a `bot_command` entity for every `/word` in the text.
fn update(id: i64, text: &str) -> Update {
    let mut entities = Vec::new();
    let mut offset = 0;

    for word in text.split(' ') {
        if word.starts_with('/') {
            entities.push(json!({ "type": "bot_command", "offset": offset, "length": word.encode_utf16().count() }));
        }
        offset += word.encode_utf16().count() + 1;
    }

    serde_json::from_value(json!({
        "update_id": id,
        "message": {
            "message_id": id,
            "date": 1,
            "chat": { "id": 777, "type": "private" },
            "from": { "id": 1, "is_bot": false, "first_name": "Ada" },
            "text": text,
            "entities": entities,
        },
    }))
    .unwrap()
}

/// A command that records its name, the typed name and the arguments.
fn recorder(name: &str, aliases: &[&str], pattern: &str, seen: &Seen) -> impl Command + use<> {
    let seen = Arc::clone(seen);

    command(name)
        .aliases(aliases.iter().copied())
        .description(format!("The {name} command"))
        .pattern(pattern)
        .handle(move |context: CommandContext| {
            let seen = Arc::clone(&seen);

            async move {
                seen.lock().unwrap().push((
                    context.name().to_owned(),
                    context.invoked_as().to_owned(),
                    context.arguments().to_vec(),
                ));

                Ok(())
            }
        })
}

fn some(value: &str) -> Option<String> {
    Some(value.to_owned())
}

#[tokio::test]
async fn commands_run_by_name_and_alias_with_parsed_arguments() {
    let server = MockServer::start().await;
    let seen = Seen::default();
    let mut bus = CommandBus::new();

    bus.add_command(recorder("greet", &["hi", "hello"], "{name} {age?: \\d+}", &seen))
        .unwrap();

    let bot = bot(&server);

    let ran = bus.process_update(&bot, &update(1, "/greet Taylor 33")).await.unwrap();
    bus.process_update(&bot, &update(2, "/hi@AcmeBot Jess")).await.unwrap();
    bus.process_update(&bot, &update(3, "/hello Sam old")).await.unwrap();

    assert_eq!(ran, vec!["greet"]);

    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen[0],
        (
            "greet".into(),
            "greet".into(),
            vec![("name".into(), some("Taylor")), ("age".into(), some("33"))]
        )
    );
    assert_eq!(
        seen[1],
        (
            "greet".into(),
            "hi".into(),
            vec![("name".into(), some("Jess")), ("age".into(), None)]
        )
    );
    assert_eq!(seen[2].2, vec![("name".into(), some("Sam")), ("age".into(), None)]);
}

#[tokio::test]
async fn every_command_of_a_message_runs_with_its_own_arguments() {
    let server = MockServer::start().await;
    let seen = Seen::default();
    let mut bus = CommandBus::new();

    bus.add_command(recorder("add", &[], "{item}", &seen)).unwrap();
    bus.add_command(recorder("remove", &[], "{item}", &seen)).unwrap();

    let ran = bus
        .process_update(&bot(&server), &update(1, "/add milk /remove eggs"))
        .await
        .unwrap();

    assert_eq!(ran, vec!["add", "remove"]);

    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen[0].2, vec![("item".into(), some("milk"))]);
    assert_eq!(seen[1].2, vec![("item".into(), some("eggs"))]);
}

#[tokio::test]
async fn messages_without_commands_run_nothing() {
    let server = MockServer::start().await;
    let seen = Seen::default();
    let mut bus = CommandBus::new();
    bus.add_command(recorder("start", &[], "", &seen)).unwrap();

    let ran = bus
        .process_update(&bot(&server), &update(1, "just text"))
        .await
        .unwrap();

    assert!(ran.is_empty());
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn help_lists_every_command_and_answers_unknown_commands() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendMessage")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": {} })))
        .mount(&server)
        .await;

    let seen = Seen::default();
    let mut bus = CommandBus::new();
    bus.add_command(HelpCommand).unwrap();
    bus.add_command(recorder("start", &["begin"], "", &seen)).unwrap();
    bus.add_command(recorder("stop", &[], "", &seen)).unwrap();

    let expected = "/help - Get a list of available commands\n/start - The start command\n/stop - The stop command\n";
    assert_eq!(bus.help_text(), expected);

    let bot = bot(&server);
    assert_eq!(
        bus.process_update(&bot, &update(1, "/help")).await.unwrap(),
        vec!["help"]
    );
    assert_eq!(
        bus.process_update(&bot, &update(2, "/listcommands")).await.unwrap(),
        vec!["help"]
    );
    assert_eq!(
        bus.process_update(&bot, &update(3, "/unknown")).await.unwrap(),
        vec!["help"]
    );

    let requests = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();

    assert_eq!(requests.len(), 3);
    assert_eq!(body, json!({ "chat_id": 777, "text": expected }));
    assert_eq!(
        bus.bot_commands()[1],
        json!({ "command": "start", "description": "The start command" })
    );
}

#[tokio::test]
async fn without_help_unknown_commands_are_ignored() {
    let server = MockServer::start().await;
    let bus = CommandBus::new();

    assert!(
        bus.process_update(&bot(&server), &update(1, "/nope"))
            .await
            .unwrap()
            .is_empty()
    );
}

#[test]
fn alias_conflicts_and_invalid_patterns_are_refused() {
    let seen = Seen::default();
    let mut bus = CommandBus::new();

    bus.add_command(recorder("start", &["go"], "", &seen)).unwrap();

    assert!(matches!(
        bus.add_command(recorder("other", &["start"], "", &seen)),
        Err(CommandError::AliasConflictsWithCommand { .. })
    ));
    assert!(matches!(
        bus.add_command(recorder("other", &["go"], "", &seen)),
        Err(CommandError::AliasConflictsWithAlias { .. })
    ));
    assert!(matches!(
        bus.add_command(recorder("broken", &[], "{id: (}", &seen)),
        Err(CommandError::InvalidPattern { .. })
    ));
    assert!(!bus.has("other") && !bus.has("broken"));

    bus.add_command(recorder("start", &["go"], "", &seen)).unwrap();
    bus.remove_command("start");
    assert!(bus.find("go").is_none());
}

struct Failing;

impl Command for Failing {
    fn name(&self) -> &str {
        "fail"
    }

    fn handle(&self, _context: CommandContext) -> BoxFuture<'_, CommandResult> {
        Box::pin(async { Err("database unavailable".into()) })
    }
}

#[tokio::test]
async fn a_failing_command_reports_its_name() {
    let server = MockServer::start().await;
    let mut bus = CommandBus::new();
    bus.add_command(Failing).unwrap();

    let error = bus
        .process_update(&bot(&server), &update(1, "/fail"))
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "Telegram command [fail] failed: database unavailable"
    );
}

#[tokio::test]
async fn commands_can_trigger_other_commands() {
    let server = MockServer::start().await;
    let seen = Seen::default();
    let mut bus = CommandBus::new();
    bus.add_command(recorder("target", &["t"], "", &seen)).unwrap();

    let ran = bus.trigger(&bot(&server), &update(1, "no command"), "t").await.unwrap();

    assert!(ran);
    assert_eq!(seen.lock().unwrap()[0].0, "target");
}

#[test]
fn registries_resolve_global_shared_grouped_and_bot_commands() {
    let seen = Seen::default();
    let mut registry = CommandRegistry::new();

    registry
        .shared("start", recorder("start", &[], "", &seen))
        .shared("stop", recorder("stop", &[], "", &seen))
        .shared("stats", recorder("stats", &[], "", &seen))
        .group("subscription", ["start", "stop"])
        .group("admin", ["subscription", "stats", "admin"])
        .bot("support", recorder("ticket", &[], "", &seen));

    let admin = registry.bus_for("main", &["admin".into()]).unwrap();
    assert_eq!(admin.names().collect::<Vec<_>>(), ["help", "start", "stop", "stats"]);

    let support = registry
        .bus_for("support", &["start".into(), "subscription".into()])
        .unwrap();
    assert_eq!(support.names().collect::<Vec<_>>(), ["help", "start", "stop", "ticket"]);

    assert!(matches!(
        registry.bus_for("main", &["missing".into()]),
        Err(CommandError::Unknown(name)) if name == "missing"
    ));

    let empty = CommandRegistry::empty().bus_for("main", &[]).unwrap();
    assert_eq!(empty.names().count(), 0);
}

#[tokio::test]
async fn long_polling_runs_commands_and_confirms_the_updates() {
    let server = MockServer::start().await;
    let updates = json!([
        serde_json::to_value(update(41, "/start")).unwrap(),
        serde_json::to_value(update(42, "/fail")).unwrap(),
        serde_json::to_value(update(43, "hello")).unwrap(),
    ]);

    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getUpdates")))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            let result = if body.get("offset").is_some() {
                json!([])
            } else {
                updates.clone()
            };

            ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": result }))
        })
        .mount(&server)
        .await;

    let seen = Seen::default();
    let mut bus = CommandBus::new();
    bus.add_command(recorder("start", &[], "", &seen)).unwrap();
    bus.add_command(Failing).unwrap();

    let bot = bot(&server);
    let received = bot
        .poll_updates(&bus, &TelegramUpdates::create().limit(10))
        .await
        .unwrap();

    assert_eq!(
        received.iter().map(|update| update.update_id).collect::<Vec<_>>(),
        [41, 42, 43]
    );
    assert_eq!(seen.lock().unwrap().len(), 1);

    let requests = server.received_requests().await.unwrap();
    let first: Value = serde_json::from_slice(&requests[0].body).unwrap();
    let confirm: Value = serde_json::from_slice(&requests[1].body).unwrap();

    assert_eq!(first, json!({ "limit": 10 }));
    assert_eq!(confirm, json!({ "offset": 44, "limit": 1 }));

    let again = bot.commands_handler(&bus).await.unwrap();
    assert_eq!(again.len(), 3);
}

#[tokio::test]
async fn get_updates_builds_its_parameters() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getUpdates")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true, "result": [] })))
        .mount(&server)
        .await;

    let request = TelegramUpdates::create()
        .latest()
        .timeout(5)
        .allowed_updates(["message"]);
    let updates = request.get(&bot(&server)).await.unwrap();

    let body: Value = serde_json::from_slice(&server.received_requests().await.unwrap()[0].body).unwrap();

    assert!(updates.is_empty());
    assert_eq!(
        body,
        json!({ "offset": -1, "timeout": 5, "allowed_updates": ["message"] })
    );
}
