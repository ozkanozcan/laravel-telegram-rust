use std::collections::BTreeMap;
use std::fmt;

use ::laravel::config::{Env, Section};
use ::laravel::time::ExactDuration;

use super::webhook::TelegramWebhookConfig;
use crate::bot::BotConfig;
use crate::commands::CommandRegistry;
use crate::manager::{BotSettings, BotsManager};
use crate::message::{ChatId, ParseMode};

/// The `telegram` configuration section, read from the environment (`config/telegram.php`).
///
/// Override single fields in `src/app.rs` with
/// `config.section_mut::<TelegramConfig>().logging = true`.
#[derive(Clone, Section)]
pub struct TelegramConfig {
    /// Bot token from @BotFather.
    #[env("TELEGRAM_BOT_TOKEN")]
    pub token: String,
    /// Default recipient: a chat id, or `@channelname`.
    #[env("TELEGRAM_CHAT_ID")]
    pub chat_id: Option<String>,
    /// Parse mode for messages that do not set one: `HTML`, `Markdown` or `MarkdownV2`.
    #[env("TELEGRAM_PARSE_MODE", default = ParseMode::Html)]
    pub parse_mode: ParseMode,
    /// Disable link previews by default.
    #[env("TELEGRAM_DISABLE_PREVIEW", default = false)]
    pub disable_web_page_preview: bool,
    /// Send silently by default.
    #[env("TELEGRAM_DISABLE_NOTIFICATION", default = false)]
    pub disable_notification: bool,
    /// API base URL without the token, for proxies, mirrors and tests.
    #[env("TELEGRAM_API_URL", default = "https://api.telegram.org/bot")]
    pub api_url: String,
    /// Request timeout.
    #[env("TELEGRAM_TIMEOUT", seconds, default = 30)]
    pub timeout: ExactDuration,
    /// Connect timeout.
    #[env("TELEGRAM_CONNECT_TIMEOUT", seconds, default = 10)]
    pub connect_timeout: ExactDuration,
    /// How many times to retry on HTTP 429.
    #[env("TELEGRAM_RETRY_TIMES", default = 3)]
    pub retry_times: u32,
    /// Milliseconds to wait between retries when Telegram sends no `retry_after`.
    #[env("TELEGRAM_RETRY_SLEEP_MS", default = 1000)]
    pub retry_sleep_ms: u64,
    /// Optional proxy URL.
    #[env("TELEGRAM_PROXY")]
    pub proxy: Option<String>,
    /// Emit a debug log line for every sent message.
    #[env("TELEGRAM_LOGGING", default = false)]
    pub logging: bool,
}

impl fmt::Debug for TelegramConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramConfig")
            .field("token", &if self.token.is_empty() { "<unset>" } else { "<redacted>" })
            .field("chat_id", &self.chat_id)
            .field("parse_mode", &self.parse_mode)
            .field("api_url", &self.api_url)
            .finish_non_exhaustive()
    }
}

impl TelegramConfig {
    /// The framework-independent client settings for this section.
    #[must_use]
    pub fn bot_config(&self) -> BotConfig {
        BotConfig {
            token: self.token.clone(),
            chat_id: self
                .chat_id
                .as_deref()
                .map(ChatId::parse)
                .filter(|chat_id| !chat_id.is_empty()),
            parse_mode: Some(self.parse_mode),
            disable_web_page_preview: self.disable_web_page_preview,
            disable_notification: self.disable_notification,
            api_url: self.api_url.clone(),
            timeout: self.timeout.into(),
            connect_timeout: self.connect_timeout.into(),
            retry_times: self.retry_times,
            retry_sleep: std::time::Duration::from_millis(self.retry_sleep_ms),
            proxy: self.proxy.clone().filter(|proxy| !proxy.is_empty()),
            logging: self.logging,
        }
    }
}

/// One more bot of [`TelegramBotsConfig`], read from `TELEGRAM_<NAME>_*` variables.
#[derive(Clone, Default)]
pub struct BotEntry {
    /// `TELEGRAM_<NAME>_TOKEN`.
    pub token: String,
    /// `TELEGRAM_<NAME>_CHAT_ID`: the bot's default recipient.
    pub chat_id: Option<String>,
    /// `TELEGRAM_<NAME>_WEBHOOK_SECRET`.
    pub webhook_secret: Option<String>,
    /// `TELEGRAM_<NAME>_WEBHOOK_URL`.
    pub webhook_url: Option<String>,
    /// `TELEGRAM_<NAME>_ALLOWED_UPDATES`, comma separated.
    pub allowed_updates: Vec<String>,
    /// `TELEGRAM_<NAME>_COMMANDS`: command groups and shared commands, comma separated.
    pub commands: Vec<String>,
}

impl fmt::Debug for BotEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BotEntry")
            .field("token", &if self.token.is_empty() { "<unset>" } else { "<redacted>" })
            .field("chat_id", &self.chat_id)
            .field("webhook_secret", &self.webhook_secret.as_ref().map(|_| "<redacted>"))
            .field("webhook_url", &self.webhook_url)
            .field("allowed_updates", &self.allowed_updates)
            .field("commands", &self.commands)
            .finish()
    }
}

impl BotEntry {
    /// A bot with this token.
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            ..Self::default()
        }
    }

    /// Read `TELEGRAM_<NAME>_*` for a bot name; `None` without a token.
    #[must_use]
    pub fn from_env(env: &Env, name: &str) -> Option<Self> {
        let prefix = env_prefix(name);
        let list = |key: &str| -> Vec<String> {
            env.get::<String>(&format!("{prefix}_{key}"))
                .map(|value| split(&value))
                .unwrap_or_default()
        };

        Some(Self {
            token: env
                .get(&format!("{prefix}_TOKEN"))
                .filter(|token: &String| !token.is_empty())?,
            chat_id: env
                .get(&format!("{prefix}_CHAT_ID"))
                .filter(|chat: &String| !chat.is_empty()),
            webhook_secret: env
                .get(&format!("{prefix}_WEBHOOK_SECRET"))
                .filter(|secret: &String| !secret.is_empty()),
            webhook_url: env
                .get(&format!("{prefix}_WEBHOOK_URL"))
                .filter(|url: &String| !url.is_empty()),
            allowed_updates: list("ALLOWED_UPDATES"),
            commands: list("COMMANDS"),
        })
    }
}

/// The prefix of a bot's variables: `TELEGRAM_` and the name in upper case, `-` written as `_`.
#[must_use]
pub fn env_prefix(name: &str) -> String {
    format!("TELEGRAM_{}", name.trim().to_ascii_uppercase().replace('-', "_"))
}

fn split(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

fn bots_from_env(env: &Env) -> Option<BTreeMap<String, BotEntry>> {
    let names = split(&env.get::<String>("TELEGRAM_BOTS")?);
    let bots: BTreeMap<_, _> = names
        .into_iter()
        .filter_map(|name| {
            let entry = BotEntry::from_env(env, &name);

            if entry.is_none() {
                tracing::warn!(bot = %name, "[LaravelTelegram] Bot listed in TELEGRAM_BOTS has no token, skipped");
            }

            Some((name, entry?))
        })
        .collect();

    Some(bots)
}

/// Several bots, webhook and command settings: the PHP SDK's `config/telegram.php`.
///
/// The default bot is the one [`TelegramConfig`] configures (`TELEGRAM_BOT_TOKEN`, ...), named
/// by `TELEGRAM_DEFAULT_BOT`. `TELEGRAM_BOTS` lists more bots, each read from
/// `TELEGRAM_<NAME>_TOKEN`, `_CHAT_ID`, `_WEBHOOK_SECRET`, `_WEBHOOK_URL`, `_ALLOWED_UPDATES` and
/// `_COMMANDS`; they share the HTTP settings (API URL, timeouts, retries, proxy, parse mode).
///
/// Register commands in code, in `src/app.rs`:
///
/// ```ignore
/// .with_config(|config, _| {
///     let bots = config.section_mut::<TelegramBotsConfig>();
///     bots.registry.shared("start", StartCommand);
///     bots.registry.group("basics", ["start"]);
///     bots.commands = vec!["basics".into()];
/// })
/// ```
#[derive(Clone, Section)]
pub struct TelegramBotsConfig {
    /// The default bot's name.
    #[env("TELEGRAM_DEFAULT_BOT", default = "default")]
    pub default: String,
    /// The default bot's webhook URL, for `telegram:webhook --setup`.
    #[env("TELEGRAM_WEBHOOK_URL")]
    pub webhook_url: Option<String>,
    /// The update types the default bot's webhook receives.
    #[env("TELEGRAM_ALLOWED_UPDATES", separator = ",")]
    pub allowed_updates: Vec<String>,
    /// Command groups and shared commands of the default bot.
    #[env("TELEGRAM_COMMANDS", separator = ",")]
    pub commands: Vec<String>,
    /// The other bots, by name.
    #[env(with = bots_from_env)]
    pub bots: BTreeMap<String, BotEntry>,
    /// Global commands, shared commands and command groups. [`HelpCommand`](crate::HelpCommand) is global unless
    /// removed with `registry.clear_global()`.
    #[section(default = CommandRegistry::new())]
    pub registry: CommandRegistry,
}

impl fmt::Debug for TelegramBotsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramBotsConfig")
            .field("default", &self.default)
            .field("webhook_url", &self.webhook_url)
            .field("allowed_updates", &self.allowed_updates)
            .field("commands", &self.commands)
            .field("bots", &self.bots)
            .field("registry", &self.registry)
            .finish()
    }
}

impl TelegramBotsConfig {
    /// Add a bot in code.
    pub fn add_bot(&mut self, name: impl Into<String>, bot: BotEntry) -> &mut Self {
        self.bots.insert(name.into(), bot);
        self
    }

    /// The webhook secret of a bot: `TELEGRAM_WEBHOOK_SECRET` for the default bot, its own for
    /// the others. `None` for an unknown bot.
    #[must_use]
    pub fn webhook_secret(&self, name: &str, webhook: Option<&TelegramWebhookConfig>) -> Option<String> {
        if name == self.default {
            return Some(webhook.map(|webhook| webhook.secret.clone()).unwrap_or_default());
        }

        self.bots
            .get(name)
            .map(|bot| bot.webhook_secret.clone().unwrap_or_default())
    }

    /// Build the [`BotsManager`]: the default bot from `telegram`, the others from
    /// [`bots`](Self::bots) with the same HTTP settings.
    ///
    /// # Errors
    ///
    /// An invalid proxy or command configuration.
    pub fn manager(
        &self,
        telegram: &TelegramConfig,
        webhook: Option<&TelegramWebhookConfig>,
    ) -> crate::Result<BotsManager> {
        let base = telegram.bot_config();

        let mut default = BotSettings::new(base.clone());
        default.webhook_secret = webhook
            .map(|webhook| webhook.secret.clone())
            .filter(|secret| !secret.is_empty());
        default.webhook_url = self.webhook_url.clone().filter(|url| !url.is_empty());
        default.allowed_updates = (!self.allowed_updates.is_empty()).then(|| self.allowed_updates.clone());
        default.commands = self.commands.clone();

        let mut builder = BotsManager::builder()
            .default_bot(&self.default)
            .commands(self.registry.clone())
            .bot(&self.default, default);

        for (name, entry) in &self.bots {
            if *name == self.default {
                continue;
            }

            let mut config = base.clone();
            config.token = entry.token.clone();
            config.chat_id = entry
                .chat_id
                .as_deref()
                .map(ChatId::parse)
                .filter(|chat_id| !chat_id.is_empty());

            let mut settings = BotSettings::new(config);
            settings.webhook_secret = entry.webhook_secret.clone();
            settings.webhook_url = entry.webhook_url.clone();
            settings.allowed_updates = (!entry.allowed_updates.is_empty()).then(|| entry.allowed_updates.clone());
            settings.commands = entry.commands.clone();

            builder = builder.bot(name, settings);
        }

        builder.build()
    }
}
