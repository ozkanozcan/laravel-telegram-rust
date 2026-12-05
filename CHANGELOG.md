# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (0.x releases may change the API between minor versions).

## [0.2.1] - 2026-12-05

### Changed

- The `laravel` feature now accepts Laravel Rust 0.2 as well as 0.1 (`laravel-rust = ">=0.1, <0.3"`). No code
  changes; the package builds and its tests pass on both lines.

## [0.2.0] - 2026-12-05

Completes the port of `laravel-notification-channels/telegram` and `irazasyed/telegram-bot-sdk`.

### Added

- Message types: `TelegramFile` (document, photo, audio, video, animation, voice, video note, sticker, live photo;
  URL, `file_id` or upload), `TelegramMediaGroup`, `TelegramLocation`, `TelegramVenue`, `TelegramContact`,
  `TelegramPoll` (polls and quizzes), `TelegramDice`, `TelegramRichMessage` and `TelegramRichMessageDraft`, with
  `FileType` and `InputFile`. `TelegramContent` holds any of them.
- File uploads as `multipart/form-data`, also in media groups (`attach://fileN`), with retries on HTTP 429.
- Shared options on every message type: `bot`, `token`, `disable_notification`, `protect_content`,
  `message_thread_id`, `direct_messages_topic_id`, `business_connection_id`, `allow_paid_broadcast`,
  `message_effect_id`, `reply_parameters`, `suggested_post_parameters`, ephemeral message parameters, `options`,
  `send_when`, `can_send`, `get_payload_value`.
- Keyboards: `button_with_callback`, `button_with_web_app`, `disabled_button`, `columns`, button styles and custom
  emoji icons, reply keyboards (`keyboard`, `keyboard_button`, `KeyboardButton`), `keyboard_markup`, `force_reply`.
- `TelegramMessage`: `line`, `line_if`, `escaped_line`, `escape_markdown`, `escape_legacy_markdown`, `entities`,
  `link_preview_options`, `normal`, and `chunk` to split long text (`chunk_text`).
- `TelegramBot`: `send_to`, `send`, `deliver_content` and `resolve_chat` for any message type, `request_with_files`,
  `with_token`, `finalize_draft`, `send_chat_action`, the `edit_message_*` methods, `stop_poll`, `delete_message`,
  `delete_messages`, `forward_message`, `copy_message`, `get_chat`, `get_chat_member`, `get_file`, `download_file`,
  `set_my_commands`, `get_my_commands`, `delete_my_commands`.
- Long polling: `TelegramUpdates` and `TelegramBot::get_updates`, `poll_updates` and `commands_handler`.
- `BotsManager` with `BotSettings`: several named bots with a default, per-bot webhook secret, URL, allowed updates
  and commands; `bot_for` and `deliver` pick a message's bot or token.
- The `commands` module: the `Command` trait, the `command(..)` builder, `CommandBus` (aliases, argument patterns
  such as `{name} {age?: \d+}`, several commands per message, UTF-16 entity offsets), `CommandContext` (`reply`,
  `reply_with`, `trigger`), the built-in `HelpCommand` and `CommandRegistry` with global commands, shared commands and
  command groups.
- Update model: `inline_query`, `chosen_inline_result`, `shipping_query`, `pre_checkout_query`, `poll`,
  `poll_answer`, `chat_member` and `chat_join_request` updates; media, contact, location, venue, poll, dice, member
  and Web App data fields on messages; `extra` keeps every unmodelled field; `Update::object_type` and `has_command`.
- Laravel Rust: the `TelegramBotsConfig` section (`TELEGRAM_DEFAULT_BOT`, `TELEGRAM_BOTS`, `TELEGRAM_<NAME>_*`,
  `TELEGRAM_WEBHOOK_URL`, `TELEGRAM_ALLOWED_UPDATES`, `TELEGRAM_COMMANDS`) and the `BotsManager` singleton; the channel
  sends every message type, honours `send_when`, `bot` and `token`, and dispatches `TelegramNotificationFailed` on
  failure; `TelegramRoute` for on-demand notifications; `TelegramWebhook::route` (one route for every bot, per-bot
  secret check, commands, `TelegramUpdateReceived` event, `404` for unknown bots) and `TelegramWebhook::for_bot`;
  the `telegram:webhook` (`--setup`, `--remove`, `--info`, `--all`) and `telegram:poll` commands.
- Tests for every new message type, uploads, several bots, per-bot webhook secrets, command parsing, `/help` and long
  polling; new webhook fixtures.

### Changed

- The `telegram` channel's message type is `TelegramContent` instead of `TelegramMessage`. Notifications returning a
  `TelegramMessage` keep compiling and messages queued by 0.1 still deserialize; in tests
  `sent.message::<Telegram>()` returns `&TelegramContent` (with `get_text`, `get_chat_id`, `get_inline_keyboard`,
  `payload`, `as_message`, and equality with `TelegramMessage`).
- `InlineButton` has a new `extra` field for the other `InlineKeyboardButton` fields and implements `Default`; struct
  literals need `..Default::default()`.
- The configured parse mode also applies to file and media group captions.
- `fixtures/webhook-updates.json`: the former `unknown` case (a poll) is now `poll`; `unknown` is a
  `message_reaction` update.

## [0.1.4] - 2026-12-02

### Added

- Webhooks. Bot API methods `set_webhook` (`WebhookConfig`: url, secret token, allowed updates, max connections,
  drop pending updates, IP address), `delete_webhook`, `get_webhook_info` (`WebhookInfo`) and `answer_callback_query`
  (`CallbackAnswer`).
- `webhook` module, framework-independent: typed `Update` parsing with serde (`message`, `edited_message`,
  `channel_post`, `edited_channel_post`, `callback_query`, `my_chat_member`; unknown fields ignored; 1 MiB body
  limit), `Update::kind()` and `Update::chat_id()`, `verify_secret_token` (constant-time check of the
  `X-Telegram-Bot-Api-Secret-Token` header; an empty configured secret refuses) and `WebhookVerifier`, which runs every
  check and maps failures to HTTP statuses.
- `TelegramWebhook`, a ready webhook handler for Laravel Rust, and the `TelegramWebhookConfig` section
  (`TELEGRAM_WEBHOOK_SECRET`). It answers `405`, `401`, `413`, `400`, `500` (callback error, so Telegram retries) or
  `200`. No route is registered automatically; the README shows how to mount it.
- `fixtures/webhook-updates.json` and tests for the methods, the parser, the verifier and the handler.
- `.env.example` with every `TELEGRAM_*` variable.

## [0.1.3] - 2026-12-02

### Added

- `fixtures/telegram.json`, shared with the PHP package `ozkanozcan/laravel-telegram`, and `tests/fixtures.rs` that runs it: request URLs, message payloads, media payloads, missing-token errors, error and retry behavior, chat id resolution and message serialization.
- `TelegramBot::endpoint(method)`: the full `<server>/bot<TOKEN>/<method>` request URL.

### Fixed

- The bot token is now redacted (raw and percent-encoded) from the description of API errors, like the PHP package does.
- An empty `api_url` now means the public Telegram server instead of building a broken URL.

## [0.1.2] - 2026-12-02

### Changed

- README states that this is a community package, not an official Laravel package, and links to the full list of OzSuite packages.

## [0.1.1] - 2026-12-02

### Changed

- Package is now part of the OzSuite family: description, keywords and README updated. No code changes.

## [0.1.0] - 2026-12-02

First release, a Rust port of the PHP package `ozkanozcan/laravel-telegram`.

### Added

- `TelegramMessage` builder: text, `HTML` / `Markdown` / `MarkdownV2`, link preview and silent flags, chat override,
  inline URL buttons, callback buttons and button rows.
- `TelegramBot` async client: `send_message`, `send_photo`, `send_document`, `get_me` and a raw `request` for any Bot
  API method, with timeouts, proxy support, configurable API base URL and retry on HTTP 429 (honours `retry_after`).
- Typed errors: `ApiError` (`TelegramApiException`) and `ChannelError` (`TelegramChannelException`).
- `laravel` feature (default): `TelegramConfig` section with the same `TELEGRAM_*` variables as the PHP package,
  `TelegramServiceProvider` (bot singleton in the container), the `telegram` notification channel and the
  `telegram:test` command.

### Changed compared with the PHP package

- The request URL is `<api_url><token>/<method>`. The PHP package inserts an extra `/` after `/bot`, which the real
  Telegram API answers with 404.
- The token check applies to every method, not only `sendMessage`.
- A message can explicitly turn previews or silent delivery off (`set_disable_preview(false)`, `set_silent(false)`) even
  when the configuration turns them on.
- The channel refuses empty messages and messages over 4,096 characters before sending.
- Transport errors are returned as `Error::Http` with the request URL removed, so the bot token never appears in
  errors or logs.
- The `en` and `tr` strings are constants in `laravel_telegram::messages`; Laravel Rust 0.1 has no translation system.
