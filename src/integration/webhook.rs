use std::fmt;

use ::laravel::config::Section;
use ::laravel::http::{HeaderMap, IntoResponse, Json, Method, Request, Response, StatusCode, header};
use serde_json::Value;

use super::config::TelegramBotsConfig;
use super::events::TelegramUpdateReceived;
use crate::manager::BotsManager;
use crate::webhook::{SECRET_TOKEN_HEADER, Update, WebhookError, WebhookVerifier};

/// The webhook configuration section, read from the environment.
///
/// It is a section of its own, next to [`TelegramConfig`](super::TelegramConfig), so that adding
/// webhooks changed no existing type.
#[derive(Clone, Section)]
pub struct TelegramWebhookConfig {
    /// The secret token given to `setWebhook`. Telegram sends it back in the
    /// `X-Telegram-Bot-Api-Secret-Token` header; the handler refuses every request while it is
    /// empty.
    #[env("TELEGRAM_WEBHOOK_SECRET")]
    pub secret: String,
}

impl fmt::Debug for TelegramWebhookConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramWebhookConfig")
            .field(
                "secret",
                &if self.secret.is_empty() {
                    "<unset>"
                } else {
                    "<redacted>"
                },
            )
            .finish()
    }
}

/// A ready webhook endpoint for Laravel Rust.
///
/// No route is registered for you. Write a handler that passes the request and your update
/// callback to [`handle`](Self::handle), and mount it on a route outside the `web` group (the
/// `api` routes, or a route file of its own), because Telegram sends no CSRF token:
///
/// ```ignore
/// use laravel::prelude::*;
/// use laravel_telegram::{TelegramWebhook, Update};
///
/// pub async fn telegram(request: Request) -> Response {
///     TelegramWebhook::from_config().handle(&request, on_update).await
/// }
///
/// async fn on_update(update: Update) -> laravel::Result<()> {
///     if let (Some(chat), Some(message)) = (update.chat_id(), &update.message) {
///         tracing::info!(chat, text = message.text.as_deref(), "Telegram message");
///     }
///
///     Ok(())
/// }
///
/// // src/routes/api.rs
/// route.post("/telegram/webhook", handlers::telegram);
/// ```
///
/// Answers: `405` for another method than `POST`, `401` when the secret token header is missing
/// or wrong, `413` for a body over the limit, `400` for a body that is not an update, `500` when
/// no secret is configured or the callback returns an error (Telegram then delivers the update
/// again, so make the callback idempotent with `update.update_id`), and `200` on success.
///
/// # Changing the answers
///
/// The defaults above are unchanged; these settings are opt-in:
///
/// - [`invalid_secret_status`](Self::invalid_secret_status) and
///   [`invalid_secret_json`](Self::invalid_secret_json) change the answer to a missing or wrong
///   secret token (for example `403` with `{"message":"Forbidden"}`).
/// - [`acknowledge_failures`](Self::acknowledge_failures) answers `200` once the secret token is
///   right, whatever happens next: a failing callback, a body over the limit or a body that is not
///   an update are logged with `tracing` and not repeated by Telegram.
/// - [`ok_json`](Self::ok_json) gives the `200` answers a JSON body (for example `{"ok":true}`).
///
/// # The secret is checked before the body is parsed, if you let it
///
/// [`handle`](Self::handle) takes a [`Request`], and Laravel Rust reads and parses a JSON body
/// before the handler runs, so a body that is not JSON gets the framework's `400` before the
/// secret token can be checked. To check the secret first, take the headers and the body as they
/// arrived and call [`handle_raw`](Self::handle_raw).
#[derive(Debug, Clone)]
pub struct TelegramWebhook {
    verifier: WebhookVerifier,
    invalid_secret_status: StatusCode,
    invalid_secret_body: Option<Value>,
    ok_body: Option<Value>,
    acknowledge_failures: bool,
}

impl TelegramWebhook {
    /// A handler using `TELEGRAM_WEBHOOK_SECRET` from the [`TelegramWebhookConfig`] section.
    ///
    /// When the section is missing (the provider is not registered) the secret is empty and every
    /// request is refused with `500`.
    ///
    /// # Panics
    ///
    /// Panics when called outside the application's context, like `laravel::config()`.
    #[must_use]
    pub fn from_config() -> Self {
        let secret = ::laravel::config()
            .get::<TelegramWebhookConfig>()
            .map(|section| section.secret.clone())
            .unwrap_or_default();

        Self::new(secret)
    }

    /// A handler using the webhook secret of a named bot: `TELEGRAM_WEBHOOK_SECRET` for the
    /// default bot, `TELEGRAM_<NAME>_WEBHOOK_SECRET` for the others. An unknown bot has no secret,
    /// so every request is refused with `500`.
    ///
    /// # Panics
    ///
    /// Panics when called outside the application's context, like `laravel::config()`.
    #[must_use]
    pub fn for_bot(name: &str) -> Self {
        let config = ::laravel::config();
        let webhook = config.get::<TelegramWebhookConfig>();
        let secret = match config.get::<TelegramBotsConfig>() {
            Some(bots) => bots.webhook_secret(name, webhook),
            None => webhook.map(|webhook| webhook.secret.clone()),
        };

        Self::new(secret.unwrap_or_default())
    }

    /// A ready route handler for every bot, with the secret check, the bot's commands and the
    /// [`TelegramUpdateReceived`] event (`commandsHandler(true)` in a webhook controller).
    ///
    /// Mount it with a `{bot}` parameter, outside the `web` group:
    ///
    /// ```ignore
    /// // src/routes/api.rs
    /// route.post("/telegram/{bot}/webhook", laravel_telegram::TelegramWebhook::route);
    /// ```
    ///
    /// Without a `{bot}` parameter the default bot is used. On top of [`handle`](Self::handle)'s
    /// answers it answers `404` for an unknown bot. A failing command or event listener answers
    /// `500`, so Telegram delivers the update again.
    pub async fn route(request: Request) -> Response {
        let bots = match ::laravel::resolve::<BotsManager>().await {
            Ok(bots) => bots,
            Err(error) => {
                tracing::error!(error = %error, "[LaravelTelegram] BotsManager is not available");

                return (StatusCode::INTERNAL_SERVER_ERROR, "telegram is not configured").into_response();
            }
        };

        let name = request
            .route("bot")
            .map_or_else(|| bots.default_name().to_owned(), str::to_owned);

        let Ok(verifier) = bots.verifier(&name) else {
            return (StatusCode::NOT_FOUND, "unknown bot").into_response();
        };

        Self::from_verifier(verifier)
            .handle(&request, async |update: Update| {
                bots.process_update(&name, &update)
                    .await
                    .map_err(|error| ::laravel::abort_with(500, error.to_string()))?;

                ::laravel::event::dispatch(TelegramUpdateReceived {
                    bot: name.clone(),
                    update,
                })
                .await
            })
            .await
    }

    /// A handler with the given secret token.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self::from_verifier(WebhookVerifier::new(secret))
    }

    fn from_verifier(verifier: WebhookVerifier) -> Self {
        Self {
            verifier,
            invalid_secret_status: StatusCode::UNAUTHORIZED,
            invalid_secret_body: None,
            ok_body: None,
            acknowledge_failures: false,
        }
    }

    /// Set the largest accepted body in bytes (default 1 MiB). `0` keeps the default.
    #[must_use]
    pub fn max_body_bytes(mut self, bytes: usize) -> Self {
        self.verifier = self.verifier.max_body_bytes(bytes);
        self
    }

    /// Answer a missing or wrong secret token with this status instead of `401`, for example
    /// `403`. Only `400` to `599` are accepted; any other value keeps the current status.
    ///
    /// An unconfigured secret is not affected: it is a server mistake and stays `500`.
    #[must_use]
    pub fn invalid_secret_status(mut self, status: u16) -> Self {
        if (400..=599).contains(&status)
            && let Ok(status) = StatusCode::from_u16(status)
        {
            self.invalid_secret_status = status;
        }

        self
    }

    /// Answer a missing or wrong secret token with this JSON body instead of the plain text
    /// `unauthorized`, for example `json!({ "message": "Forbidden" })`.
    #[must_use]
    pub fn invalid_secret_json(mut self, body: Value) -> Self {
        self.invalid_secret_body = Some(body);
        self
    }

    /// Give every `200` answer this JSON body instead of an empty one, for example
    /// `json!({ "ok": true })`. Telegram ignores the body.
    #[must_use]
    pub fn ok_json(mut self, body: Value) -> Self {
        self.ok_body = Some(body);
        self
    }

    /// Answer `200` whatever happens once the secret token is right, so Telegram never delivers
    /// the update again. Off by default.
    ///
    /// With it on, a callback that returns an error, a body over the limit and a body that is not
    /// an update are logged with `tracing` (the update id and the error, never the secret or the
    /// bot token) and answered `200`. A wrong secret token, a wrong method and an unconfigured
    /// secret are still refused. A callback that panics is not caught.
    #[must_use]
    pub fn acknowledge_failures(mut self, acknowledge: bool) -> Self {
        self.acknowledge_failures = acknowledge;
        self
    }

    /// Verify the request, parse its update and call `handler` with it.
    ///
    /// The request body has already been parsed by Laravel Rust at this point; see
    /// [`handle_raw`](Self::handle_raw) to check the secret token before any parsing.
    pub async fn handle<F>(&self, request: &Request, handler: F) -> Response
    where
        F: AsyncFnOnce(Update) -> ::laravel::Result<()>,
    {
        let body = request.content().map_or(&[][..], |bytes| &bytes[..]);

        self.process(
            request.method().as_str(),
            request.header(SECRET_TOKEN_HEADER),
            body,
            handler,
        )
        .await
    }

    /// Like [`handle`](Self::handle), for a handler that takes the method, the headers and the raw
    /// body instead of a [`Request`]. Nothing is parsed before the secret token is checked, so a
    /// wrong secret token is answered as such even when the body is not JSON.
    ///
    /// The body extractor of the framework underneath (`axum::body::Bytes`) hands over the bytes
    /// as they arrived:
    ///
    /// ```ignore
    /// use axum::body::Bytes;
    /// use laravel::http::{HeaderMap, Method};
    ///
    /// pub async fn telegram(method: Method, headers: HeaderMap, body: Bytes) -> Response {
    ///     TelegramWebhook::from_config()
    ///         .handle_raw(&method, &headers, &body, on_update)
    ///         .await
    /// }
    /// ```
    pub async fn handle_raw<F>(&self, method: &Method, headers: &HeaderMap, body: &[u8], handler: F) -> Response
    where
        F: AsyncFnOnce(Update) -> ::laravel::Result<()>,
    {
        let secret = headers.get(SECRET_TOKEN_HEADER).and_then(|value| value.to_str().ok());

        self.process(method.as_str(), secret, body, handler).await
    }

    async fn process<F>(&self, method: &str, secret: Option<&str>, body: &[u8], handler: F) -> Response
    where
        F: AsyncFnOnce(Update) -> ::laravel::Result<()>,
    {
        let update = match self.verifier.verify(method, secret, body) {
            Ok(update) => update,
            Err(error) => return self.reject(&error),
        };

        let update_id = update.update_id;

        match handler(update).await {
            Ok(()) => self.ok(),
            Err(error) => {
                tracing::error!(update_id, error = %error, "[LaravelTelegram] Webhook update handler failed");

                if self.acknowledge_failures {
                    self.ok()
                } else {
                    (StatusCode::INTERNAL_SERVER_ERROR, "update handler failed").into_response()
                }
            }
        }
    }

    fn ok(&self) -> Response {
        match &self.ok_body {
            Some(body) => Json(body).into_response(),
            None => StatusCode::OK.into_response(),
        }
    }

    fn reject(&self, error: &WebhookError) -> Response {
        if self.acknowledge_failures && matches!(error, WebhookError::BodyTooLarge | WebhookError::InvalidUpdate(_)) {
            tracing::warn!(error = %error, "[LaravelTelegram] Webhook body refused, answering 200");

            return self.ok();
        }

        if matches!(error, WebhookError::InvalidSecretToken) {
            return match &self.invalid_secret_body {
                Some(body) => (self.invalid_secret_status, Json(body)).into_response(),
                None => (self.invalid_secret_status, "unauthorized").into_response(),
            };
        }

        reject(error)
    }
}

fn reject(error: &WebhookError) -> Response {
    let status = StatusCode::from_u16(error.status()).unwrap_or(StatusCode::BAD_REQUEST);

    match error {
        WebhookError::MethodNotAllowed => (status, [(header::ALLOW, "POST")], "method not allowed").into_response(),
        WebhookError::MissingSecret => {
            tracing::error!("[LaravelTelegram] {error}");

            (status, "webhook secret is not configured").into_response()
        }
        WebhookError::InvalidSecretToken => (status, "unauthorized").into_response(),
        WebhookError::BodyTooLarge => (status, "payload too large").into_response(),
        _ => (status, "bad request").into_response(),
    }
}
