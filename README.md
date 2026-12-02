# laravel-telegram

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. See [all OzSuite packages](#ozsuite-packages).

Telegram Bot notifications for [Laravel Rust](https://laravel.com/rust), with a standalone Bot API client you can use
without the framework. It is the Rust port of the PHP package
[`ozkanozcan/laravel-telegram`](https://github.com/ozkanozcan/laravel-telegram).

> **Beta notice.** Laravel Rust (`laravel-rust` 0.1.x) is in beta and its API may change before 1.0. All framework
> code in this crate lives in the `integration` module behind the `laravel` feature, so a framework change only
> touches that layer. The core client and message builder do not depend on the framework.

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

The provider registers the `telegram` config section, a `TelegramBot` singleton in the container, the `telegram`
notification channel and the `telegram:test` command.

## Configuration

Settings are read from the environment, with the same variable names as the PHP package. Put them in `.env`:

| Variable | Default | Meaning |
| --- | --- | --- |
| `TELEGRAM_BOT_TOKEN` | empty | Bot token from @BotFather. |
| `TELEGRAM_CHAT_ID` | none | Default recipient: chat id or `@channelname`. |
| `TELEGRAM_PARSE_MODE` | `HTML` | `HTML`, `Markdown` or `MarkdownV2`. |
| `TELEGRAM_DISABLE_PREVIEW` | `false` | Disable link previews by default. |
| `TELEGRAM_DISABLE_NOTIFICATION` | `false` | Send silently by default. |
| `TELEGRAM_API_URL` | `https://api.telegram.org/bot` | API base URL, without the token. |
| `TELEGRAM_TIMEOUT` | `30` | Request timeout in seconds. |
| `TELEGRAM_CONNECT_TIMEOUT` | `10` | Connect timeout in seconds. |
| `TELEGRAM_RETRY_TIMES` | `3` | Retries on HTTP 429. |
| `TELEGRAM_RETRY_SLEEP_MS` | `1000` | Wait between retries when Telegram sends no `retry_after`. |
| `TELEGRAM_PROXY` | none | Proxy URL. |
| `TELEGRAM_LOGGING` | `false` | Emit a `tracing` debug event for every sent message. |

To change one field in code, use `config.section_mut::<TelegramConfig>()` in `with_config`.
The bot token is never logged, is redacted from `Debug` output and is removed from transport errors.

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

## Using the bot directly

The bot is a container singleton:

```rust
use laravel_telegram::{TelegramBot, TelegramMessage};

let bot = laravel::resolve::<TelegramBot>().await?;
bot.send_message(-1001234567, TelegramMessage::create("Build finished").html()).await?;
```

Or inject it with `Inject<TelegramBot>` in handlers and commands. There is no facade in Rust. Without the framework,
build it yourself:

```rust
use laravel_telegram::{BotConfig, TelegramBot};

let bot = TelegramBot::new(BotConfig::new("123456:ABC").chat_id("@mychannel"))?;

bot.send_message("@mychannel", "Hello").await?;
bot.send_photo(42, "https://example.com/photo.jpg").await?;
bot.send_document(42, "BQACAgIAAxkBAAI...").await?;
let me = bot.get_me().await?;
let anything = bot.request("getChat", serde_json::json!({ "chat_id": 42 })).await?;
```

`send_photo_with` and `send_document_with` take extra parameters (`caption`, `parse_mode`, ...) as a JSON map.
Errors are typed: `Error::Api(ApiError)` with `code()`, `description()`, `is_rate_limit()`, `is_bot_blocked()` and
`is_bad_request()`; `Error::Channel(ChannelError)` for a missing token or chat id; `Error::Http` for transport
failures. HTTP 429 answers are retried up to `retry_times`.

## Message reference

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

Messages are `Serialize + Deserialize`, so queued notifications carry them. `Telegram`'s `check` rejects empty text and
text over 4,096 characters when the notification is built.

## The `telegram:test` command

```shell
laravel telegram:test
laravel telegram:test --chat_id=-1001234567 --message="Hello"
```

It calls `getMe`, prints the bot's username, name and id, then sends a test message to `--chat_id` or
`TELEGRAM_CHAT_ID`.

## Feature flags

| Feature | Default | Enables |
| --- | --- | --- |
| `laravel` | yes | `TelegramConfig`, `TelegramServiceProvider`, the `Telegram` channel and `telegram:test`. Depends on `laravel-rust` with default features off. |

With `--no-default-features` you get `TelegramBot`, `TelegramMessage` and the error types only. The HTTP stack
(`reqwest` 0.13 with rustls and the `ring` provider) matches `laravel-rust`, so applications compile one copy.

## Translations

Laravel Rust 0.1 has no translation system. The PHP `en` and `tr` strings are constants in `laravel_telegram::messages`
(and `messages::tr`).

## Testing

```shell
cargo test
cargo test --no-default-features
```

Tests use a local mock server and never call Telegram. In your application, use `notification::fake()` and
`sent.message::<Telegram>()` to assert on notifications.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan.

| Crate | What it does |
|---|---|
| **laravel-telegram** | Telegram Bot notification channel |
| [laravel-whatsapp](https://crates.io/crates/laravel-whatsapp) | WhatsApp Business Cloud API notification channel |
| [laravel-twilio](https://crates.io/crates/laravel-twilio) | Twilio SMS, MMS, WhatsApp and voice notifications |
| [laravel-netgsm](https://crates.io/crates/laravel-netgsm) | NetGSM SMS notifications (Turkey) |
| [laravel-iletimerkezi](https://crates.io/crates/laravel-iletimerkezi) | İleti Merkezi SMS notifications (Turkey) |
| [laravel-qrcode](https://crates.io/crates/laravel-qrcode) | QR codes as SVG or PNG |
| [laravel-barcode](https://crates.io/crates/laravel-barcode) | 1D barcodes: Code 128, EAN, UPC and more |
| [laravel-sqids](https://crates.io/crates/laravel-sqids) | Short, unique ids with Sqids |
| [laravel-hashids](https://crates.io/crates/laravel-hashids) | Hashids, compatible with PHP vinkla/hashids |
| [laravel-captcha](https://crates.io/crates/laravel-captcha) | reCAPTCHA, Cloudflare Turnstile and hCaptcha |
| [laravel-geoip](https://crates.io/crates/laravel-geoip) | IP geolocation with MaxMind, ipinfo and ip-api |
| [laravel-breadcrumbs](https://crates.io/crates/laravel-breadcrumbs) | Breadcrumbs with HTML and JSON-LD output |
| [laravel-slug](https://crates.io/crates/laravel-slug) | URL slugs for models, Turkish-aware |

## License

MIT. See [LICENSE](LICENSE).
