//! The whole answer of the Bot API, for [`TelegramBot::request_raw`](crate::TelegramBot::request_raw).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{ApiError, Result};

/// The Bot API answer envelope: `ok`, and `result` or `description`, `error_code` and
/// `parameters`.
///
/// It serializes back to the envelope Telegram sent (the HTTP status is not part of it), so
/// `serde_json::to_string_pretty(&response)` prints what Telegram said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiResponse {
    /// Whether the call succeeded.
    pub ok: bool,
    /// The result of a successful call. Its type depends on the method (`true` for `setWebhook`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// The human readable reason of a failure. The bot token is stripped from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Telegram's error code of a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<i64>,
    /// Extra information of a failure, such as `retry_after` or `migrate_to_chat_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Value>,
    /// Every other field of the answer, kept as JSON.
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
    /// The HTTP status of the answer. Not part of the envelope.
    #[serde(skip)]
    pub status: u16,
}

impl ApiResponse {
    /// Read an envelope from a decoded body; `None` when it is not one (not an object, or `ok` is
    /// missing or not a boolean).
    pub(crate) fn from_body(body: &Value, status: u16) -> Option<Self> {
        body.get("ok").and_then(Value::as_bool)?;

        let mut response: Self = serde_json::from_value(body.clone()).ok()?;
        response.status = status;

        Some(response)
    }

    /// Seconds Telegram asked us to wait (`parameters.retry_after`), when it said so.
    #[must_use]
    pub fn retry_after(&self) -> Option<u64> {
        self.parameters
            .as_ref()
            .and_then(|parameters| parameters.get("retry_after"))
            .and_then(Value::as_u64)
    }

    /// The `result` of a successful answer, or the failure as an [`ApiError`] (code from
    /// `error_code`, else the HTTP status), the way [`TelegramBot::request`](crate::TelegramBot::request)
    /// reports it.
    ///
    /// # Errors
    ///
    /// An [`ApiError`] when `ok` is false.
    pub fn into_result(self) -> Result<Value> {
        if self.ok {
            return Ok(self.result.unwrap_or(Value::Null));
        }

        let retry_after = self.retry_after();
        let code = self.error_code.unwrap_or_else(|| i64::from(self.status));
        let mut error = ApiError::new(
            self.description
                .unwrap_or_else(|| crate::messages::UNKNOWN_API_ERROR.to_owned()),
            code,
        );

        if let Some(seconds) = retry_after {
            error = error.with_retry_after(seconds);
        }

        Err(error.into())
    }
}
