use std::fmt;

use ::laravel::config::Section;
use ::laravel::http::{IntoResponse, Request, Response, StatusCode, header};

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
#[derive(Debug, Clone)]
pub struct TelegramWebhook {
    verifier: WebhookVerifier,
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

    /// A handler with the given secret token.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            verifier: WebhookVerifier::new(secret),
        }
    }

    /// Set the largest accepted body in bytes (default 1 MiB). `0` keeps the default.
    #[must_use]
    pub fn max_body_bytes(mut self, bytes: usize) -> Self {
        self.verifier = self.verifier.max_body_bytes(bytes);
        self
    }

    /// Verify the request, parse its update and call `handler` with it.
    pub async fn handle<F>(&self, request: &Request, handler: F) -> Response
    where
        F: AsyncFnOnce(Update) -> ::laravel::Result<()>,
    {
        let body = request.content().map_or(&[][..], |bytes| &bytes[..]);
        let secret = request.header(SECRET_TOKEN_HEADER);

        let update = match self.verifier.verify(request.method().as_str(), secret, body) {
            Ok(update) => update,
            Err(error) => return reject(&error),
        };

        let update_id = update.update_id;

        match handler(update).await {
            Ok(()) => StatusCode::OK.into_response(),
            Err(error) => {
                tracing::error!(update_id, error = %error, "[LaravelTelegram] Webhook update handler failed");

                (StatusCode::INTERNAL_SERVER_ERROR, "update handler failed").into_response()
            }
        }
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
