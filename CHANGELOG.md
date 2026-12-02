# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (0.x releases may change the API between minor versions).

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
