//! Long polling: `TelegramUpdates` (`getUpdates`) and the polling commands handler.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::bot::TelegramBot;
use crate::commands::{CommandBus, CommandError};
use crate::error::{ApiError, Result};
use crate::webhook::Update;

/// The parameters of a `getUpdates` call (`TelegramUpdates`).
///
/// ```
/// use laravel_telegram::TelegramUpdates;
///
/// let request = TelegramUpdates::create().limit(10).timeout(25);
///
/// assert_eq!(request.payload()["limit"], 10);
/// ```
///
/// Long polling and a webhook exclude each other: delete the webhook before polling.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramUpdates {
    params: Map<String, Value>,
}

impl TelegramUpdates {
    /// No parameters: every pending update, up to Telegram's limit of 100.
    #[must_use]
    pub fn create() -> Self {
        Self::default()
    }

    /// Return at most this many updates, 1 to 100 (`limit`).
    #[must_use]
    pub fn limit(mut self, limit: u32) -> Self {
        self.params.insert("limit".into(), json!(limit));
        self
    }

    /// Return updates from this id on; earlier updates are confirmed and dropped by Telegram.
    #[must_use]
    pub fn offset(mut self, offset: i64) -> Self {
        self.params.insert("offset".into(), json!(offset));
        self
    }

    /// Return only the latest update (`latest`, offset `-1`).
    #[must_use]
    pub fn latest(self) -> Self {
        self.offset(-1)
    }

    /// Wait up to this many seconds for an update (long polling). Keep it below the client's
    /// request timeout (`TELEGRAM_TIMEOUT`, 30 seconds by default).
    #[must_use]
    pub fn timeout(mut self, seconds: u32) -> Self {
        self.params.insert("timeout".into(), json!(seconds));
        self
    }

    /// Receive only these update types.
    #[must_use]
    pub fn allowed_updates<I, S>(mut self, kinds: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let kinds: Vec<String> = kinds.into_iter().map(Into::into).collect();
        self.params.insert("allowed_updates".into(), json!(kinds));
        self
    }

    /// Add or override parameters (`options`).
    #[must_use]
    pub fn options(mut self, options: Map<String, Value>) -> Self {
        self.params.extend(options);
        self
    }

    /// The `getUpdates` parameters (`toArray`).
    #[must_use]
    pub fn payload(&self) -> Value {
        Value::Object(self.params.clone())
    }

    /// Fetch the updates (`get`).
    ///
    /// # Errors
    ///
    /// See [`TelegramBot::get_updates`].
    pub async fn get(&self, bot: &TelegramBot) -> Result<Vec<Update>> {
        bot.get_updates(self).await
    }
}

impl TelegramBot {
    /// Fetch pending updates (`getUpdates`).
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message); also an [`ApiError`] with code `0` when the
    /// result is not a list of updates.
    pub async fn get_updates(&self, request: &TelegramUpdates) -> Result<Vec<Update>> {
        let result = self.request("getUpdates", request.payload()).await?;

        serde_json::from_value(result)
            .map_err(|error| ApiError::new(format!("Unexpected getUpdates result: {error}"), 0).into())
    }

    /// Fetch pending updates, run their commands and confirm them (`commandsHandler(false)`).
    ///
    /// Updates are confirmed with a second `getUpdates` call whose offset follows the last one,
    /// like the PHP SDK does. A failing command is logged and does not stop the other updates,
    /// so one bad update cannot block the queue.
    ///
    /// # Errors
    ///
    /// [`CommandError::Telegram`] when `getUpdates` fails.
    pub async fn poll_updates(
        &self,
        bus: &CommandBus,
        request: &TelegramUpdates,
    ) -> std::result::Result<Vec<Update>, CommandError> {
        let updates = self.get_updates(request).await?;

        for update in &updates {
            if let Err(error) = bus.process_update(self, update).await {
                tracing::error!(update_id = update.update_id, error = %error, "[LaravelTelegram] Command failed");
            }
        }

        if let Some(last) = updates.iter().map(|update| update.update_id).max() {
            self.get_updates(&TelegramUpdates::create().offset(last + 1).limit(1))
                .await?;
        }

        Ok(updates)
    }

    /// [`poll_updates`](Self::poll_updates) without parameters, the PHP SDK's
    /// `commandsHandler(false)`.
    ///
    /// # Errors
    ///
    /// See [`poll_updates`](Self::poll_updates).
    pub async fn commands_handler(&self, bus: &CommandBus) -> std::result::Result<Vec<Update>, CommandError> {
        self.poll_updates(bus, &TelegramUpdates::create()).await
    }
}
