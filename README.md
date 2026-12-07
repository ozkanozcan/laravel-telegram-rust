# laravel-telegram

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. A community package, not an official Laravel package. See [all OzSuite packages](https://github.com/ozkanozcan/laravel-rust-packages).

Telegram for [Laravel Rust](https://laravel.com/rust): a notification channel with every Telegram message type, a
bot SDK with several bots, webhooks and commands, and a standalone Bot API client you can use without the framework.

It ports three PHP packages:

- [`ozkanozcan/laravel-telegram`](https://github.com/ozkanozcan/laravel-telegram), the package this crate started from;
- [`laravel-notification-channels/telegram`](https://github.com/laravel-notification-channels/telegram): text, files,
  media groups, locations, venues, contacts, polls, dice, rich messages, keyboards and the Telegram client;
- [`irazasyed/telegram-bot-sdk`](https://github.com/irazasyed/telegram-bot-sdk) with its Laravel integration: several
  bots, a webhook route with secret-token checks, commands with aliases and arguments, a generated `/help`, and long
  polling.

The [feature tables](#php-feature-map) map both PHP packages to this crate, and [Not ported](#not-ported) lists what
is left out and why.

> **Beta notice.** Laravel Rust (`laravel-rust` 0.1.x and 0.2.x) is in beta and its API may change before 1.0. All framework
> code in this crate lives in the `integration` module behind the `laravel` feature, so a framework change only
> touches that layer. The core client, message builders, bot manager and commands do not depend on the framework.

## Installation

```shell
cargo add laravel-telegram
```

Use only the client, without Laravel Rust:

```shell
cargo add laravel-telegram --no-default-features
```

## Register the provider

Laravel Rust has no package auto-discovery. Add the provider in `src/app.rs`:

```rust
use laravel::Application;
use laravel_telegram::TelegramServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(TelegramServiceProvider);
})
```

The provider registers the `telegram` config sections, the `TelegramBot` (default bot) and `BotsManager` (every bot)
singletons, the `telegram` notification channel and the `telegram:test`, `telegram:webhook` and `telegram:poll`
commands.

## Configuration

Settings are read from the environment. Put them in `.env` (`.env.example` lists them all):

| Variable | Default | Meaning |
| --- | --- | --- |
| `TELEGRAM_BOT_TOKEN` | empty | Bot token from @BotFather. |
| `TELEGRAM_CHAT_ID` | none | Default recipient: chat id or `@channelname`. |
| `TELEGRAM_PARSE_MODE` | `HTML` | `HTML`, `Markdown` or `MarkdownV2`, for text and captions that set none. |
| `TELEGRAM_DISABLE_PREVIEW` | `false` | Disable link previews by default. |
| `TELEGRAM_DISABLE_NOTIFICATION` | `false` | Send silently by default. |
| `TELEGRAM_API_URL` | `https://api.telegram.org/bot` | API base URL, without the token (a local Bot API server or a proxy). |
| `TELEGRAM_TIMEOUT` | `30` | Request timeout in seconds. |
| `TELEGRAM_CONNECT_TIMEOUT` | `10` | Connect timeout in seconds. |
| `TELEGRAM_RETRY_TIMES` | `3` | Retries on HTTP 429. |
| `TELEGRAM_RETRY_SLEEP_MS` | `1000` | Wait between retries when Telegram sends no `retry_after`. |
| `TELEGRAM_PROXY` | none | Proxy URL. |
| `TELEGRAM_LOGGING` | `false` | Emit a `tracing` debug event for every sent message. |
| `TELEGRAM_WEBHOOK_SECRET` | empty | Secret token for incoming webhooks (see [Webhooks](#webhooks)). |
| `TELEGRAM_WEBHOOK_URL` | none | Webhook URL that `telegram:webhook --setup` registers. |
| `TELEGRAM_ALLOWED_UPDATES` | none | Update types the webhook receives, comma separated. |
| `TELEGRAM_COMMANDS` | none | Command groups and shared commands of the default bot (see [Commands](#commands)). |
| `TELEGRAM_DEFAULT_BOT` | `default` | Name of the bot configured above. |
| `TELEGRAM_BOTS` | none | More bots, comma separated (see [Several bots](#several-bots)). |

To change one field in code, use `config.section_mut::<TelegramConfig>()` (or `TelegramBotsConfig`) in `with_config`.
Bot tokens and webhook secrets are never logged, are redacted from `Debug` output and are removed from transport
errors.

## Sending a notification

Build a `TelegramMessage` with a `#[via(Telegram)]` method, and implement `Receives<Telegram>` on the notifiable:

```rust
use laravel::notification;
use laravel::notification::Receives;
use laravel_telegram::{Telegram, TelegramMessage};

impl Receives<Telegram> for User {
    fn route(&self) -> Option<String> {
        self.telegram_chat_id.clone()
    }
}

pub struct InvoicePaid {
    pub invoice_id: i64,
}

#[notification]
impl InvoicePaid {
    #[via(Telegram)]
    fn telegram(&self, user: &User) -> TelegramMessage {
        TelegramMessage::create(format!("<b>Invoice #{}</b> is paid, {}.", self.invoice_id, user.name))
            .button("View invoice", "https://example.com/invoices")
    }
}

notification::to(&user).queue(InvoicePaid { invoice_id: 7 }).await?;
```

The chat is chosen in this order, like the PHP package: the message's own `.to(chat_id)`, then the notifiable's route,
then `TELEGRAM_CHAT_ID`. `route` returning `None` skips Telegram for that notifiable; returning
`Some(Telegram::DEFAULT_ROUTE.to_owned())` means "use `TELEGRAM_CHAT_ID`".

A complete example is in [`examples/notification.rs`](examples/notification.rs).

The `#[via(Telegram)]` method may return any message type below: they all convert into `TelegramContent`, the
channel's message. Messages are `Serialize + Deserialize`, so queued notifications carry them.

## Message types

Every type has the same shared options (see [Shared options](#shared-options)). Configured defaults apply to what a
message does not set: `TELEGRAM_PARSE_MODE` to text and captions, `TELEGRAM_DISABLE_PREVIEW` to text,
`TELEGRAM_DISABLE_NOTIFICATION` to every type but drafts.

### Text

```rust
use laravel_telegram::TelegramMessage;

TelegramMessage::create("*Invoice paid*")
    .markdown()
    .line("Amount: 49 EUR")
    .escaped_line("Plan: Pro (yearly)") // escaped for the parse mode set so far
    .line_if(user.is_new, "Welcome aboard!")
    .link_preview_options(json!({ "is_disabled": true }))
    .chunk(4096); // split long text into several messages, keyboard on the last one
```

`normal()` sends without any parse mode. `TelegramMessage::escape_markdown` and `escape_legacy_markdown` escape text
for MarkdownV2 and legacy Markdown. `entities(json)` sets explicit entities.

### Files

```rust
use laravel_telegram::{FileType, InputFile, TelegramFile};

TelegramFile::create("Your invoice").document("https://example.com/invoice.pdf");
TelegramFile::create("Receipt").photo("/var/app/storage/receipt.png"); // an existing local file is uploaded
TelegramFile::new().sticker("CAACAgIAAxkBAAI..."); // a file_id
TelegramFile::new().file(InputFile::bytes(pdf_bytes, "report.pdf"), FileType::Document);
TelegramFile::new().file_id("AgACAgIAAxk...", FileType::Photo); // skip the local file check
TelegramFile::new().url("https://example.com/a.mp4", FileType::Video);
```

Shortcuts: `photo`, `audio`, `document`, `video`, `animation`, `voice`, `video_note`, `sticker` and `live_photo`. A
string that names an existing local file is uploaded with `multipart/form-data`, anything else is sent as a URL or
`file_id`, like the PHP package; `InputFile::remote`, `InputFile::path` and `InputFile::bytes` say it explicitly.
Captions are dropped for video notes and stickers. Also: `caption_entities(json)`, `show_caption_above_media(bool)`
and the parse mode methods. An invalid identifier or an unreadable file fails with a `400` `ApiError` before
anything is sent.

### Media groups

```rust
use laravel_telegram::{InputFile, TelegramMediaGroup};

TelegramMediaGroup::create()
    .photo("https://example.com/one.jpg", Some("First"))
    .video(InputFile::path("/tmp/clip.mp4"), None)
    .document(InputFile::bytes(bytes, "notes.pdf"), Some("Notes"));
```

`photo`, `video`, `audio`, `document` and `live_photo` items. Uploads are attached as `attach://file0`, `attach://file1`,
...; captions carry the album's parse mode.

### Locations, venues, contacts, dice

```rust
use laravel_telegram::{TelegramContact, TelegramDice, TelegramLocation, TelegramVenue};

TelegramLocation::create(41.0082, 28.9784).live_period(600).heading(90).horizontal_accuracy(15.0);
TelegramVenue::create(41.0082, 28.9784, "Office", "Main Street 1").google_place_id("ChIJ...");
TelegramContact::create("+905551112233").first_name("Ada").last_name("Lovelace").vcard("BEGIN:VCARD...");
TelegramDice::create().emoji("\u{1F3AF}");
```

### Polls

```rust
use laravel_telegram::TelegramPoll;

TelegramPoll::create("Where do we eat?")
    .choices(["Pizza", "Sushi", "Kebab"])
    .is_anonymous(false)
    .allows_multiple_answers(true)
    .open_period(3600);

TelegramPoll::create("2 + 2?").choices(["3", "4"]).quiz([1]).explanation("Basic math");
```

Also `description`, `description_parse_mode`, `explanation_parse_mode`, the `*_entities` methods, `allows_revoting`,
`shuffle_options`, `allow_adding_options`, `hide_results_until_closes`, `members_only`, `country_codes`,
`close_date`, `media`, `explanation_media` and `choice_objects` for `InputPollOption` objects.

### Rich messages and drafts

Rich messages (Bot API 10.1 `sendRichMessage`) are built from one Markdown or HTML document, or from blocks:

```rust
use laravel_telegram::TelegramRichMessage;
use serde_json::json;

TelegramRichMessage::create()
    .heading("Invoice #1234 paid", 1)
    .paragraph(json!(["Thanks, ", { "type": "bold", "text": "Ada" }, "!"]))
    .photo_block(json!({ "type": "photo", "media": "https://example.com/receipt.jpg" }), None)
    .list_block([json!("Plan: Pro"), json!("Amount: 49 EUR")])
    .divider()
    .footer("Questions? Reply to this message.")
    .button("View invoice", "https://example.com/invoices/1234");
```

Also `markdown`, `html`, `rtl`, `skip_entity_detection`, `media(id, json)`, `preformatted`, `math`, `anchor`,
`blockquote`, `expandable_blockquote`, `pullquote`, `details`, `table`, `buttons`, `thinking`, `map`, the other
`*_block` media blocks and `block(json)` for any other block type.

A `TelegramRichMessageDraft` streams a temporary answer (private chats only) and is finalized into a permanent message:

```rust
use laravel_telegram::TelegramRichMessageDraft;

let mut draft = TelegramRichMessageDraft::create().to(chat_id).draft_id(chat_id).can_stop(true);

for part in stream {
    buffer.push_str(&part);
    draft = draft.markdown(&buffer);
    bot.send(draft.clone()).await?;
}

bot.finalize_draft(chat_id, &draft).await?;
```

### Shared options

Every message type has these builder methods:

| Method | Effect |
| --- | --- |
| `to(chat)` | Recipient, wins over the route and the default chat. |
| `bot(name)` / `token(token)` | Send with a named bot of the `BotsManager`, or with another token. |
| `silent()` / `set_silent(bool)` / `disable_notification(bool)` | Silent delivery. |
| `protect_content(bool)` | No forwarding or saving. |
| `message_thread_id(id)` / `direct_messages_topic_id(id)` | Forum topic or direct messages topic. |
| `business_connection_id(id)`, `allow_paid_broadcast(bool)`, `message_effect_id(id)` | Business, paid broadcast, effects. |
| `reply_parameters(json)` / `suggested_post_parameters(json)` | Reply and suggested post objects. |
| `receiver_user_id(id)`, `callback_query_id(id)`, `replace_callback_query_message(bool)`, `ephemeral_message_parameters(map)` | Ephemeral messages. |
| `button(text, url)`, `callback_button(text, data)` (`button_with_callback`), `button_with_web_app(text, url)`, `disabled_button(text)` | Inline buttons, each in a new row. |
| `button_row([InlineButton, ..])`, `columns(n)` | Several buttons in a row; or lay all inline buttons out `n` per row. |
| `keyboard(text)`, `keyboard_button(KeyboardButton)`, `keyboard_columns(n)` | Reply keyboard (one-time, resized, 2 per row). |
| `keyboard_markup(json)`, `force_reply(bool)` | Any reply markup; force the reply interface. |
| `options(map)` / `option(key, value)` | Any other parameter, applied last. |
| `send_when(bool)` / `can_send()` | Skip the message when the condition is false. |
| `get_chat_id()`, `get_payload_value(key)`, `payload()` | Accessors. |

`InlineButton::url(..).style("danger").icon_custom_emoji_id("..")` styles a button; `InlineButton::with(key, value)`
sets any other `InlineKeyboardButton` field. The last keyboard method called decides the `reply_markup`.

## On-demand notifications

A `TelegramRoute` is a notifiable that is only a chat, for people who are not stored as models:

```rust
use laravel_telegram::TelegramRoute;

notification::to(&TelegramRoute::new(-1001234567)).send(InvoicePaid { invoice_id: 7 }).await?;
notification::to(&TelegramRoute::default_chat()).send(InvoicePaid { invoice_id: 7 }).await?; // TELEGRAM_CHAT_ID
```

The notification implements its `#[via(Telegram)]` method for `TelegramRoute`.

## Failure handling

When the channel cannot send a message it dispatches a `TelegramNotificationFailed` event, then returns the error.
The event carries the bot name, the chat (`to`), the method, the request payload, the error text and the Telegram
error code:

```rust
use laravel::event::{Event, listener};
use laravel_telegram::TelegramNotificationFailed;

#[listener]
async fn telegram_failed(event: Event<TelegramNotificationFailed>) {
    tracing::error!(to = ?event.to, code = ?event.code, "Telegram notification failed: {}", event.error);
}
```

## Using the bot directly

The default bot is a container singleton:

```rust
use laravel_telegram::{TelegramBot, TelegramMessage, TelegramPoll};

let bot = laravel::resolve::<TelegramBot>().await?;
bot.send_message(-1001234567, TelegramMessage::create("Build finished").html()).await?;
bot.send_to(-1001234567, TelegramPoll::create("Deploy?").choices(["Yes", "No"])).await?;
```

Or inject it with `Inject<TelegramBot>` in handlers and commands. There is no facade in Rust. Without the framework,
build it yourself:

```rust
use laravel_telegram::{BotConfig, TelegramBot, TelegramFile};

let bot = TelegramBot::new(BotConfig::new("123456:ABC").chat_id("@mychannel"))?;

bot.send_message("@mychannel", "Hello").await?;
bot.send(TelegramFile::create("Report").document("/tmp/report.pdf")).await?; // to the default chat
bot.send_chat_action(42, "typing").await?;
bot.edit_message_text(serde_json::json!({ "chat_id": 42, "message_id": 7, "text": "Updated" })).await?;
bot.delete_message(42, 7).await?;
let bytes = bot.download_file("BQACAgIAAxkBAAI...").await?;
let anything = bot.request("getChatAdministrators", serde_json::json!({ "chat_id": 42 })).await?;

// The whole answer, not only `result`: `ok`, `description`, `error_code`, `parameters`.
let answer = bot.request_raw("setWebhook", serde_json::json!({ "url": "https://example.com/hook" })).await?;
println!("{}", serde_json::to_string_pretty(&answer)?);
```

| Method | Bot API |
| --- | --- |
| `send_to(chat, message)` / `send(message)` / `deliver_content(route, message)` | Any message type, with defaults and uploads. |
| `send_message`, `send_photo(_with)`, `send_document(_with)` | `sendMessage`, `sendPhoto`, `sendDocument` (0.1 methods). |
| `send_chat_action`, `forward_message`, `copy_message` | `sendChatAction`, `forwardMessage`, `copyMessage`. |
| `edit_message_text`, `edit_message_caption`, `edit_message_media`, `edit_message_reply_markup` | Edit methods, JSON parameters. |
| `stop_poll`, `delete_message`, `delete_messages` | `stopPoll`, `deleteMessage`, `deleteMessages`. |
| `get_me`, `get_chat`, `get_chat_member`, `get_file`, `download_file` | Information and files. |
| `set_my_commands`, `get_my_commands`, `delete_my_commands` | The command menu. |
| `get_updates`, `poll_updates`, `commands_handler` | Long polling (see [Long polling](#long-polling)). |
| `set_webhook`, `delete_webhook`, `get_webhook_info`, `answer_callback_query` | Webhooks. |
| `finalize_draft` | `sendRichMessage` from a draft. |
| `request(method, json)` / `request_with_files(method, params, files)` | Any other method, with or without uploads. They return the `result` field. |
| `request_raw(method, json)` | Any other method, returning the whole answer as an `ApiResponse` (see below). |

Errors are typed: `Error::Api(ApiError)` with `code()`, `description()`, `is_rate_limit()`, `is_bot_blocked()` and
`is_bad_request()`; `Error::Channel(ChannelError)` for a missing token or chat id; `Error::Http` for transport
failures. HTTP 429 answers are retried up to `retry_times`. Content refused before sending (an invalid file
identifier, a draft without its id, ...) is a `400` `ApiError`, the way Telegram would report it.

#### The whole answer: `request_raw`

`request` returns the `result` of Telegram's answer. When you need the rest of the envelope (`ok`, `description`,
`error_code`, `parameters`), for example to print what `setWebhook` answered, call `request_raw`, which returns an
`ApiResponse` with those fields, `extra` for fields it does not model, and the HTTP `status`. It serializes back to
the envelope Telegram sent.

- Telegram's refusals are data, not errors: an answer with `ok: false` is `Ok(response)`. Check `response.ok`, or
  call `response.into_result()` to get the `result` or the same `ApiError` that `request` would have returned.
- It is an `Err` when there is no Telegram answer to read: a missing token (`ChannelError`), a transport failure
  (`Error::Http`), or an HTTP answer that is not an envelope, such as a proxy's error page (`ApiError` with the HTTP
  status).
- The retry policy is `request`'s: HTTP 429 answers are retried up to `retry_times`; when the retries run out the last
  answer (`ok: false`, `error_code` 429, `retry_after()`) is returned.
- The bot token is stripped from `description`. `request` itself is unchanged.

## Several bots

The bot configured by `TELEGRAM_BOT_TOKEN` is the default bot, named by `TELEGRAM_DEFAULT_BOT` (`default`).
`TELEGRAM_BOTS` lists more bots; each reads its own variables, with the name in upper case and `-` written as `_`:

```dotenv
TELEGRAM_BOT_TOKEN=111:main
TELEGRAM_DEFAULT_BOT=main
TELEGRAM_WEBHOOK_SECRET=main-secret

TELEGRAM_BOTS=support,sales-team
TELEGRAM_SUPPORT_TOKEN=222:support
TELEGRAM_SUPPORT_CHAT_ID=-1001234567
TELEGRAM_SUPPORT_WEBHOOK_SECRET=support-secret
TELEGRAM_SUPPORT_WEBHOOK_URL=https://example.com/api/telegram/support/webhook
TELEGRAM_SUPPORT_ALLOWED_UPDATES=message,callback_query
TELEGRAM_SUPPORT_COMMANDS=ops
TELEGRAM_SALES_TEAM_TOKEN=333:sales
```

Every bot shares the HTTP settings (API URL, parse mode, timeouts, retries, proxy). Add bots in code with
`config.section_mut::<TelegramBotsConfig>().add_bot("name", BotEntry::new(token))`. Use them through the
`BotsManager` singleton:

```rust
use laravel_telegram::{BotsManager, TelegramMessage};

let bots = laravel::resolve::<BotsManager>().await?;

bots.default_bot().send_message(1, "From the default bot").await?;
bots.bot("support")?.send_message(1, "From the support bot").await?;
bots.get(None)?; // the default bot

// Or pick the bot on the message, also in notifications:
TelegramMessage::create("Ticket #7 closed").bot("support");
```

Without the framework, build the manager yourself:

```rust
use laravel_telegram::{BotConfig, BotSettings, BotsManager, CommandRegistry};

let bots = BotsManager::builder()
    .default_bot("main")
    .bot("main", BotSettings::new(BotConfig::new("111:main")).webhook_secret("main-secret"))
    .bot("support", BotSettings::new(BotConfig::new("222:support")).commands(["ops"]))
    .commands(CommandRegistry::new())
    .build()?;
```

## Webhooks

Telegram can post every update your bot receives (messages, button presses, being added to or
removed from a chat) to an HTTPS endpoint of your application.

### 1. Choose a secret

Telegram sends the secret you give it back in the `X-Telegram-Bot-Api-Secret-Token` header of
every update, so your endpoint can tell Telegram from anyone else. It must be 1 to 256 characters
of `A-Z`, `a-z`, `0-9`, `_` and `-`. Put it in `.env`:

```dotenv
TELEGRAM_WEBHOOK_SECRET=a-long-random-string_0123456789
```

The handler refuses every request while the secret is empty; verification is never skipped.

### 2. Mount the handler

No route is registered for you. Write a handler that passes the request and your update callback
to `TelegramWebhook`, and mount it outside the `web` group (Telegram sends no CSRF token), for
example in `src/routes/api.rs`:

```rust
use laravel::prelude::*;
use laravel_telegram::{CallbackAnswer, TelegramBot, TelegramMessage, TelegramWebhook, Update, UpdateKind};

pub async fn telegram(request: Request) -> Response {
    TelegramWebhook::from_config().handle(&request, on_update).await
}

async fn on_update(update: Update) -> laravel::Result<()> {
    let bot = laravel::resolve::<TelegramBot>().await?;

    if let Some(query) = &update.callback_query {
        bot.answer_callback_query(&CallbackAnswer::new(&query.id).text("Done")).await?;
    } else if update.kind() == UpdateKind::Message
        && let Some(chat) = update.chat_id()
    {
        bot.send_message(chat, TelegramMessage::create("Got it")).await?;
    }

    Ok(())
}
```

```rust
// src/routes/api.rs (served under /api)
route.post("/telegram/webhook", handlers::telegram);
```

The handler answers:

| Status | When |
| --- | --- |
| `200` | The update was handled. |
| `400` | The body is not a Telegram update. |
| `401` | The secret token header is missing or wrong. |
| `405` | The method is not `POST` (with `Allow: POST`). |
| `413` | The body is over the limit (1 MiB, change it with `.max_body_bytes(n)`). |
| `500` | No secret is configured, or your callback returned an error. |

Telegram delivers an update again after a `500`, so make the callback idempotent (`update.update_id`
is unique). `TelegramWebhook::new(secret)` takes the secret directly instead of reading the
configuration.

#### Changing the answers

The table above is the default. Three opt-in settings change what Telegram is told, for applications that want a
different contract (for example a `403` for a wrong secret and a `200` whenever the secret is right):

```rust
use laravel::prelude::*;
use laravel_telegram::{TelegramWebhook, Update};
use serde_json::json;

pub async fn telegram(request: Request) -> Response {
    TelegramWebhook::from_config()
        .invalid_secret_status(403)                          // default 401
        .invalid_secret_json(json!({ "message": "Forbidden" })) // default: the text "unauthorized"
        .acknowledge_failures(true)                          // default false
        .ok_json(json!({ "ok": true }))                      // default: an empty 200
        .handle(&request, on_update)
        .await
}
```

| Setting | Effect |
| --- | --- |
| `invalid_secret_status(code)` | The status for a missing or wrong secret token. Only `400` to `599` are accepted. An unconfigured secret stays `500`. |
| `invalid_secret_json(value)` | The JSON body of that answer. |
| `acknowledge_failures(true)` | Once the secret is right, answer `200` whatever happens next. A callback that returns an error, a body over the limit and a body that is not an update are logged with `tracing` and not retried by Telegram. A wrong secret, a wrong method and an unconfigured secret are still refused. A panicking callback is not caught. |
| `ok_json(value)` | The JSON body of every `200` answer. |

The logs name the update id and the error, never the secret token or the bot token.

#### Checking the secret before the body is parsed

`handle` takes a `Request`, and Laravel Rust reads and parses a JSON body before your handler runs. A body that is
not JSON therefore gets the framework's `400` before the secret can be checked, and a caller without the secret can
tell a malformed body from a refused one. When the secret must be checked first (or when `acknowledge_failures` must
also cover malformed JSON), take the method, the headers and the raw body and call `handle_raw`, which parses
nothing until the secret is verified:

```rust
use axum::body::Bytes;
use laravel::http::{HeaderMap, Method};

pub async fn telegram(method: Method, headers: HeaderMap, body: Bytes) -> Response {
    TelegramWebhook::from_config()
        .invalid_secret_status(403)
        .acknowledge_failures(true)
        .handle_raw(&method, &headers, &body, on_update)
        .await
}
```

`axum::body::Bytes` is the framework's body extractor (add `axum` to your dependencies); `String` works too when the
body is UTF-8. The checks run in this order: method, secret token, body size, update JSON.

### 3. Register the webhook

```rust
use laravel_telegram::{TelegramBot, WebhookConfig};

let bot = laravel::resolve::<TelegramBot>().await?;

bot.set_webhook(
    &WebhookConfig::new("https://example.com/api/telegram/webhook")
        .secret_token(&laravel::config().section::<laravel_telegram::TelegramWebhookConfig>().secret)
        .allowed_updates(["message", "callback_query", "my_chat_member"]),
)
.await?;

let info = bot.get_webhook_info().await?; // url, pending_update_count, last_error_message, ...
bot.delete_webhook(false).await?;         // back to no webhook; `true` also drops pending updates
```

`WebhookConfig` also takes `max_connections`, `drop_pending_updates` and `ip_address`. A missing URL
or a secret Telegram would refuse is reported as a `400` `ApiError` without calling Telegram.

### A route for every bot

`TelegramWebhook::route` is a ready handler for every bot: it reads the bot from the `{bot}` route parameter, checks
that bot's secret, runs that bot's [commands](#commands) and dispatches a `TelegramUpdateReceived` event:

```rust
// src/routes/api.rs (served under /api)
route.post("/telegram/{bot}/webhook", laravel_telegram::TelegramWebhook::route);
```

```rust
use laravel::event::{Event, listener};
use laravel_telegram::TelegramUpdateReceived;

#[listener]
async fn telegram_update(event: Event<TelegramUpdateReceived>) -> laravel::Result<()> {
    tracing::info!(bot = %event.bot, update = event.update.update_id, "Telegram update");

    Ok(())
}
```

It answers like `handle` above, plus `404` for an unknown bot; a failing command or listener answers `500`, so
Telegram delivers the update again. Without a `{bot}` parameter it serves the default bot. For a custom callback with
one bot's secret, use `TelegramWebhook::for_bot("support").handle(&request, callback)`. `telegram:webhook --setup`
registers each bot's URL, secret and allowed updates.

### Updates

`Update` is typed with serde. It holds `update_id` and one of `message`, `edited_message`, `channel_post`,
`edited_channel_post` (`IncomingMessage`), `callback_query`, `my_chat_member`, `chat_member`, `inline_query`,
`chosen_inline_result`, `poll`, `poll_answer`, `chat_join_request`, `shipping_query` or `pre_checkout_query`. Fields
it does not model are kept as JSON in `extra`. `update.kind()` says which one is set (`UpdateKind::Unknown` for other
types), `update.object_type()` names it (also for unknown types), `update.chat_id()` returns the chat and
`update.has_command()` whether the message holds a `/command`. Messages carry text, captions, entities, photos,
documents, audio, video, voice, animations, video notes, stickers, contacts, locations, venues, polls, dice, new and
left members and Web App data. The object types live in `laravel_telegram::webhook`.

### Without the framework

The checks do not depend on Laravel Rust. `WebhookVerifier::new(secret).verify(method,
secret_header, body)` checks the method, the secret (in constant time), the body size and the JSON,
and returns the `Update` or a `WebhookError` whose `status()` is the HTTP status to answer.
`verify_secret_token(header, secret)` and `Update::parse(body)` are available on their own.

## Commands

A command answers a `/command` of an incoming message. Implement `Command` on a type, or build one from a closure:

```rust
use laravel_telegram::commands::{BoxFuture, Command, CommandContext, CommandResult, command};

struct Start;

impl Command for Start {
    fn name(&self) -> &str {
        "start"
    }

    fn aliases(&self) -> Vec<String> {
        vec!["begin".into()]
    }

    fn description(&self) -> &str {
        "Start the conversation"
    }

    fn handle(&self, context: CommandContext) -> BoxFuture<'_, CommandResult> {
        Box::pin(async move {
            context.reply("Welcome!").await?;

            Ok(())
        })
    }
}

let greet = command("greet")
    .aliases(["hello"])
    .description("Greet someone")
    .pattern("{name} {age?: \\d+}")
    .handle(async |context| {
        let name = context.argument("name").unwrap_or("stranger").to_owned();
        context.reply(format!("Hello {name}!")).await?;

        Ok(())
    });
```

The pattern lists whitespace separated arguments: `{name}` takes everything up to the next space, `{id: \d+}` takes a
regular expression; every argument is optional and is `None` when it does not match (`{age?}` says so explicitly).
`/greet@MyBot Ada 36` and `/hello Ada` both run `greet`. A message with several commands runs each with its own
arguments. `CommandContext` gives the bot, the update, the arguments, `chat_id()`, `reply(any message)`,
`reply_with(method, json)` and `trigger(name)` to run another command. Handlers return `CommandResult`, so `?` works
with `laravel::Error` and this crate's errors.

The built-in `HelpCommand` (`/help`, alias `/listcommands`) answers with one line per command:

```text
/help - Get a list of available commands
/start - Start the conversation
/greet - Greet someone
```

and also answers unknown commands, like the PHP SDK.

### Registering commands

`CommandRegistry` holds global commands (every bot gets them; `/help` is one by default), shared commands referenced
by key, and command groups of keys and other groups. Each bot lists its groups and shared commands. In Laravel Rust,
register them in `src/app.rs`:

```rust
use laravel_telegram::TelegramBotsConfig;

Application::configure()
    .with_config(|config, _| {
        let bots = config.section_mut::<TelegramBotsConfig>();

        bots.registry
            .global(Start)
            .shared("greet", greet)
            .shared("stats", Stats)
            .group("ops", ["greet", "stats"])
            .bot("support", Ticket); // one bot only

        bots.commands = vec!["ops".into()]; // the default bot's groups (or TELEGRAM_COMMANDS=ops)
    })
```

Other bots list theirs in `TELEGRAM_<NAME>_COMMANDS`. Without the framework, use a `CommandBus` directly
(`add_command`, `remove_command`, `process_update(&bot, &update)`) or give a registry to `BotsManager::builder()`.
`CommandBus::bot_commands()` feeds `bot.set_my_commands(..)`, so Telegram shows the commands in its menu.

## Long polling

Instead of a webhook, a bot can fetch its updates (delete the webhook first):

```rust
use laravel_telegram::TelegramUpdates;

let updates = TelegramUpdates::create().limit(10).timeout(25).get(&bot).await?;

// Fetch, run the commands, confirm: the PHP SDK's commandsHandler(false).
let handled = bot.poll_updates(&bus, &TelegramUpdates::create().timeout(25)).await?;
let handled = bots.poll_updates("support", &TelegramUpdates::create()).await?;
```

A failing command is logged and does not block the other updates. In Laravel Rust, `telegram:poll` runs the loop:

```shell
laravel telegram:poll            # the default bot, until stopped
laravel telegram:poll support --once --timeout=0
```

It runs the bot's commands and dispatches `TelegramUpdateReceived` for every update.

## Console commands

```shell
laravel telegram:test                                        # getMe, then a test message
laravel telegram:test --chat_id=-1001234567 --message="Hello"
laravel telegram:webhook --setup                             # register the default bot's webhook
laravel telegram:webhook support --info                      # show Telegram's webhook status
laravel telegram:webhook --all --info
laravel telegram:webhook support --remove                    # asks for confirmation
laravel telegram:poll [bot] [--once] [--timeout=25]
```

`telegram:webhook --setup` needs an `https://` URL (`TELEGRAM_WEBHOOK_URL` or `TELEGRAM_<NAME>_WEBHOOK_URL`) and sends
the bot's secret and allowed updates.

## PHP feature map

### `laravel-notification-channels/telegram`

| PHP | Rust |
| --- | --- |
| `TelegramMessage` (`content`, `line`, `lineIf`, `escapedLine`, `escapeMarkdown`, `escapeLegacyMarkdown`, `entities`, `linkPreviewOptions`, `chunk`) | `TelegramMessage` (`content`/`text`, `line`, `line_if`, `escaped_line`, `escape_markdown`, `escape_legacy_markdown`, `entities`, `link_preview_options`, `chunk`) |
| `TelegramFile` (`file`, `fileId`, `url`, `photo`, `audio`, `document`, `video`, `animation`, `voice`, `videoNote`, `sticker`, `livePhoto`, `captionEntities`, `showCaptionAboveMedia`) | `TelegramFile` with the same methods in snake case; `InputFile` for uploads |
| `TelegramMediaGroup` | `TelegramMediaGroup` |
| `TelegramLocation`, `TelegramVenue`, `TelegramContact`, `TelegramPoll`, `TelegramDice` | Same names |
| `TelegramRichMessage`, `TelegramRichMessageDraft` (`finalize`) | Same names; `TelegramBot::finalize_draft` |
| `TelegramUpdates` (`limit`, `latest`, `options`, `get`) | `TelegramUpdates` (also `offset`, `timeout`, `allowed_updates`) |
| `ParseMode`, `FileType` enums | `ParseMode`, `FileType` |
| `parseMode`, `normal` | `parse_mode`, `html`, `markdown`, `markdown_v2`, `normal` |
| `button`, `buttonWithCallback`, `buttonWithWebApp`, `disabledButton`, `$columns`, `style`, `iconCustomEmojiId` | `button`, `button_with_callback`, `button_with_web_app`, `disabled_button`, `columns(n)`, `InlineButton::style`, `InlineButton::icon_custom_emoji_id` |
| `keyboard`, `keyboardMarkup`, `forceReply` | `keyboard`, `keyboard_button`, `keyboard_markup`, `force_reply` |
| `to`, `token`, `disableNotification`, `protectContent`, `messageThreadId`, `directMessagesTopicId`, `businessConnectionId`, `allowPaidBroadcast`, `messageEffectId`, `replyParameters`, `suggestedPostParameters`, `options` | Same names in snake case |
| `ephemeralMessageParameters`, `receiverUserId`, `callbackQueryId`, `replaceCallbackQueryMessage` | Same names in snake case |
| `sendWhen`, `canSend`, `getPayloadValue`, `toNotGiven`, `toArray` | `send_when`, `can_send`, `get_payload_value`, `to_not_given`, `payload` |
| `TelegramChannel` with `routeNotificationForTelegram` | The `Telegram` channel with `Receives<Telegram>` |
| `Notification::route('telegram', $id)` | `TelegramRoute::new(id)` |
| `NotificationFailed` event (`to`, `request`, `exception`) | `TelegramNotificationFailed` event |
| `Telegram` client and facade (`sendMessage`, `sendFile`, `sendPoll`, ..., `editMessage*`, `stopPoll`, `deleteMessage(s)`, `sendChatAction`, `getUpdates`) | `TelegramBot` from the container (`send_to`, `edit_message_*`, `stop_poll`, `delete_message(s)`, `send_chat_action`, `get_updates`, `request`) |
| `services.telegram.base_uri`, HTTP options | `TELEGRAM_API_URL`, `TELEGRAM_TIMEOUT`, `TELEGRAM_CONNECT_TIMEOUT`, `TELEGRAM_PROXY` |
| Retry once on 429 with `retry_after` | Retry up to `TELEGRAM_RETRY_TIMES` with `retry_after` |

### `irazasyed/telegram-bot-sdk`

| PHP | Rust |
| --- | --- |
| `BotsManager` (`bot`, `getBotConfig`, `getDefaultBotName`, `hasBot`, `getBots`) | `BotsManager` (`bot`, `get`, `settings`, `default_name`, `has_bot`, `names`) |
| `config/telegram.php` `bots`, `default` | `TELEGRAM_BOTS`, `TELEGRAM_<NAME>_*`, `TELEGRAM_DEFAULT_BOT`, or `TelegramBotsConfig` in code |
| `commands`, `shared_commands`, `command_groups`, per-bot `commands` | `CommandRegistry::global`, `shared`, `group`, `bot`; `TELEGRAM_<NAME>_COMMANDS` |
| `Api` methods (`sendMessage`, `sendPhoto`, ..., `getMe`, `getFile`, `setMyCommands`) | `TelegramBot` typed helpers and message builders |
| `Api::__call` / `post` for any method | `TelegramBot::request`, `request_with_files` |
| `InputFile` | `InputFile` (`remote`, `path`, `bytes`) |
| `downloadFile` | `TelegramBot::download_file` (returns the bytes) |
| `setWebhook`, `deleteWebhook`/`removeWebhook`, `getWebhookInfo` | `set_webhook`, `delete_webhook`, `get_webhook_info`; `BotsManager::set_webhook`, `remove_webhook`, `webhook_info` |
| Webhook controller with `getWebhookUpdate` | `TelegramWebhook::route` (per bot, secret-token check), `TelegramWebhook::handle`, `Update::parse` |
| `Objects\Update` (`objectType`, `getMessage`, `getChat`, `hasCommand`) | `Update` (`kind`, `object_type`, `any_message`, `chat`, `chat_id`, `has_command`) |
| `Command` (`name`, `aliases`, `description`, `pattern`, `handle`, `argument`, `getArguments`, `triggerCommand`) | `Command` trait or `command(..)` builder; `CommandContext::argument`, `arguments`, `trigger` |
| `replyWithMessage`, `replyWithPhoto`, ... | `CommandContext::reply(any message)`, `reply_with(method, json)` |
| `CommandBus` (`addCommand(s)`, `removeCommand(s)`, `getCommands`, alias conflict errors) | `CommandBus` (`add_command(s)`, `remove_command(s)`, `commands`, `CommandError`) |
| `HelpCommand` (`/help`, `/listcommands`, also for unknown commands) | `HelpCommand` |
| `commandsHandler(true)` | `TelegramWebhook::route`, `BotsManager::process_update`, `CommandBus::process_update` |
| `commandsHandler(false)` | `TelegramBot::commands_handler`, `poll_updates`; `BotsManager::poll_updates`; `telegram:poll` |
| `UpdateWasReceived` event | `TelegramUpdateReceived` (webhook route and `telegram:poll`) |
| `telegram:webhook {bot?} --setup --remove --info --all` | `telegram:webhook` with the same arguments |
| `Keyboard` / `Button` builders | The keyboard methods of the message builders, `InlineButton`, `KeyboardButton`, `keyboard_markup(json)` |

## Not ported

- **Blade views** (`view()` on messages): Laravel Rust renders templates differently; render the text yourself and pass
  it to `content`.
- **The per-message `onError` closure**: messages must serialize for queued delivery, and closures do not. Listen to
  `TelegramNotificationFailed`, or handle the error the send returns. The event has no notifiable or notification
  object, because a Laravel Rust channel only receives the route and the message.
- **`sendWhen` with a closure**: it takes a `bool`; compute the condition when building the message.
- **Typed builders for every Bot API method and object**: stickers sets, payments, passport, games, forum topics, chat
  administration, inline query answers and the rest go through `request` / `request_with_files`; incoming objects
  without a type of their own are kept as JSON.
- **The SDK's `Keyboard` and `Button` classes**: keyboards are built on the messages; any other markup goes through
  `keyboard_markup(json)`.
- **The `league/event` emitter (`on()`)**: replaced by Laravel Rust events (`TelegramUpdateReceived`); the
  framework-independent core has no event system of its own.
- **Command dependency injection** (`resolve_command_dependencies`): commands are plain Rust values; resolve services
  inside the handler with `laravel::resolve`.
- **`reconnect`, `disconnect`, `setDefaultBot` at runtime**: the `BotsManager` is built once at boot from the
  configuration.
- **`async_requests` and `http_client_handler`**: the client is always async; only the timeouts, proxy and API URL are
  configurable.
- **The webhook `certificate` upload** for self-signed certificates: call `setWebhook` with `request_with_files`.
- **`Emojify` and `Entities` helpers** of the SDK.
- **Lumen support** and the PHP config file publishing: configuration comes from the environment and `with_config`.

## Changes in 0.2

0.2.0 is additive with two exceptions:

- The channel's message type is now `TelegramContent` instead of `TelegramMessage`, so notifications can return any
  message type. A `#[via(Telegram)]` method returning `TelegramMessage` keeps compiling. In tests,
  `sent.message::<Telegram>()` returns a `&TelegramContent`, which has `get_text()`, `get_chat_id()`,
  `get_inline_keyboard()`, `payload()`, `as_message()` and compares equal to a `TelegramMessage`. Messages queued by
  0.1 still deserialize.
- `InlineButton` has a new `extra` field and implements `Default`; struct literals need `..Default::default()`.

The configured parse mode now also applies to file and media group captions, and `TelegramMessage::button` still adds
a new row (call `.columns(2)` for the PHP package's layout).

## Message reference (0.1 methods)

| Method | PHP equivalent | Effect |
| --- | --- | --- |
| `TelegramMessage::create(text)` / `new()` | `create` | New message. |
| `text(..)` / `content(..)` | `text` / `content` | Set the text. |
| `html()` / `markdown()` / `markdown_v2()` | same | Set the parse mode (`parse_mode(ParseMode)` too). |
| `disable_preview()` / `set_disable_preview(bool)` | `disablePreview` | Link previews off or explicit on. |
| `silent()` / `set_silent(bool)` | `silent` | No notification sound, or explicit off. |
| `to(chat_id)` | `to` | Recipient override. |
| `button(text, url)` | `button` | URL button in a new row. |
| `callback_button(text, data)` | `callbackButton` | Callback button in a new row. |
| `button_row([InlineButton, ..])` | `buttonRow` | Several buttons in one row. |
| `get_text()` / `get_chat_id()` | `getText` / `getChatId` | Accessors. |
| `payload()` | `toArray` | The `sendMessage` payload as JSON. |

The channel's check rejects a text message without text, text over 4,096 characters without `chunk`, a file without
a file and an empty media group, when the notification is built.

## Feature flags

| Feature | Default | Enables |
| --- | --- | --- |
| `laravel` | yes | `TelegramConfig`, `TelegramBotsConfig`, `TelegramServiceProvider`, the `Telegram` channel, `TelegramRoute`, the `TelegramWebhook` handler and route, the events and the console commands. Depends on `laravel-rust` with default features off. |

With `--no-default-features` you get `TelegramBot`, every message type, `BotsManager`, the `commands` module,
`TelegramUpdates`, the error types and the `webhook` module. The HTTP stack (`reqwest` 0.13 with rustls and the `ring`
provider) matches `laravel-rust`, so applications compile one copy.

## Translations

Laravel Rust 0.1 has no translation system. The PHP `en` and `tr` strings are constants in `laravel_telegram::messages`
(and `messages::tr`).

## Testing

```shell
cargo test
cargo test --no-default-features
```

Tests use a local mock server and never call Telegram. The PHP and Rust versions share `fixtures/telegram.json`
(request URLs, payloads, error and retry behavior, chat id resolution, message serialization), run by `tests/fixtures.rs`. Webhook updates are in `fixtures/webhook-updates.json`. `tests/messages.rs` covers every message type and upload, `tests/commands.rs` and `tests/bots.rs` the commands, long polling and several bots, `tests/laravel_bots.rs` the Laravel side. In your application, use `notification::fake()` and
`sent.message::<Telegram>()` to assert on notifications.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan. The full, up-to-date list lives at [ozkanozcan/laravel-rust-packages](https://github.com/ozkanozcan/laravel-rust-packages).

## Support and custom work

This package is built and maintained by [Özkan Özcan](https://ozkanozcan.com). See it running in the
[live demo](https://rustdemo.ozkanozcan.com).

Need a fix sooner, a custom feature, a port of another Laravel package, or a project moved to Laravel Rust?
[Hire me](https://ozkanozcan.com/laravel-rust/?utm_source=github&utm_medium=readme&utm_campaign=laravel-telegram-rust): I reply within one working day.

## License

MIT. See [LICENSE](LICENSE).
