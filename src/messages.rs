//! User-facing strings.
//!
//! The PHP package ships `en` and `tr` translation files. Laravel Rust 0.1 has no translation
//! system, so every string lives here as a constant: the `en` set at module level, the `tr` set in
//! [`tr`]. Placeholders keep the PHP `:name` syntax. Where the PHP text mentions
//! `routeNotificationForTelegram()`, the Rust text names `Receives<Telegram>` instead.

/// `missing_token`.
pub const MISSING_TOKEN: &str = "Telegram bot token is not configured. Set TELEGRAM_BOT_TOKEN in your .env file.";
/// `missing_chat_id`.
pub const MISSING_CHAT_ID: &str = "No Telegram chat_id provided. Implement Receives<Telegram> on your notifiable or set TELEGRAM_CHAT_ID in your .env file.";
/// `api_error`.
pub const API_ERROR: &str = "Telegram API Error [:code]: :description";
/// `rate_limited`.
pub const RATE_LIMITED: &str = "Telegram rate limit reached. Retrying after :seconds second(s).";
/// `max_retries`.
pub const MAX_RETRIES: &str = "Max retry attempts reached while calling Telegram API.";
/// `send_success`.
pub const SEND_SUCCESS: &str = "Message sent to chat_id [:chat_id] successfully.";
/// `bot_blocked`.
pub const BOT_BLOCKED: &str = "The bot has been blocked by the user.";

/// Description used when Telegram sends none.
pub const UNKNOWN_API_ERROR: &str = "Unknown Telegram API error";

/// The Turkish (`tr`) strings.
pub mod tr {
    /// `missing_token`.
    pub const MISSING_TOKEN: &str =
        "Telegram bot token'u yapılandırılmamış. .env dosyanıza TELEGRAM_BOT_TOKEN ekleyin.";
    /// `missing_chat_id`.
    pub const MISSING_CHAT_ID: &str = "Telegram chat_id belirtilmedi. Bildirim alıcınızda Receives<Telegram> uygulayın veya .env dosyanıza TELEGRAM_CHAT_ID ekleyin.";
    /// `api_error`.
    pub const API_ERROR: &str = "Telegram API Hatası [:code]: :description";
    /// `rate_limited`.
    pub const RATE_LIMITED: &str = "Telegram hız sınırına ulaşıldı. :seconds saniye sonra tekrar deneniyor.";
    /// `max_retries`.
    pub const MAX_RETRIES: &str = "Telegram API çağrısında maksimum yeniden deneme sayısına ulaşıldı.";
    /// `send_success`.
    pub const SEND_SUCCESS: &str = "Mesaj chat_id [:chat_id] adresine başarıyla gönderildi.";
    /// `bot_blocked`.
    pub const BOT_BLOCKED: &str = "Bot kullanıcı tarafından engellendi.";
}
