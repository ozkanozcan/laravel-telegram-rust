//! Several named bots with a default one (`BotsManager`).

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

use crate::bot::{BotConfig, TelegramBot};
use crate::commands::{CommandBus, CommandError, CommandRegistry};
use crate::content::TelegramContent;
use crate::error::{Error, Result};
use crate::message::ChatId;
use crate::updates::TelegramUpdates;
use crate::webhook::{Update, WebhookConfig, WebhookInfo, WebhookVerifier};

/// The settings of one bot of a [`BotsManager`]: the client settings and the webhook and command
/// settings of the PHP SDK's `bots.<name>` config entry.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct BotSettings {
    /// The client settings, token and default chat included.
    pub config: BotConfig,
    /// The webhook secret token; the webhook refuses every request while it is empty.
    pub webhook_secret: Option<String>,
    /// The HTTPS URL `telegram:webhook --setup` registers.
    pub webhook_url: Option<String>,
    /// The update types the webhook receives.
    pub allowed_updates: Option<Vec<String>>,
    /// Command group names and shared command keys of the [`CommandRegistry`] this bot gets.
    pub commands: Vec<String>,
}

impl fmt::Debug for BotSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BotSettings")
            .field("config", &self.config)
            .field("webhook_secret", &self.webhook_secret.as_ref().map(|_| "<redacted>"))
            .field("webhook_url", &self.webhook_url)
            .field("allowed_updates", &self.allowed_updates)
            .field("commands", &self.commands)
            .finish()
    }
}

impl BotSettings {
    /// Settings with these client settings.
    #[must_use]
    pub fn new(config: BotConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// Set the webhook secret token.
    #[must_use]
    pub fn webhook_secret(mut self, secret: impl Into<String>) -> Self {
        self.webhook_secret = Some(secret.into());
        self
    }

    /// Set the webhook URL.
    #[must_use]
    pub fn webhook_url(mut self, url: impl Into<String>) -> Self {
        self.webhook_url = Some(url.into());
        self
    }

    /// Receive only these update types through the webhook.
    #[must_use]
    pub fn allowed_updates<I, S>(mut self, kinds: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_updates = Some(kinds.into_iter().map(Into::into).collect());
        self
    }

    /// Give the bot these command groups and shared commands.
    #[must_use]
    pub fn commands<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.commands = names.into_iter().map(Into::into).collect();
        self
    }

    /// The `setWebhook` request for these settings, `None` without a webhook URL.
    #[must_use]
    pub fn webhook_config(&self) -> Option<WebhookConfig> {
        let url = self.webhook_url.as_ref().filter(|url| !url.is_empty())?;
        let mut webhook = WebhookConfig::new(url);
        webhook.secret_token = self.webhook_secret.clone().filter(|secret| !secret.is_empty());
        webhook.allowed_updates = self.allowed_updates.clone().filter(|kinds| !kinds.is_empty());

        Some(webhook)
    }
}

/// No bot with this name is configured (`TelegramBotNotFoundException`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Bot [{0}] is not configured. Add it to TELEGRAM_BOTS or register it in code.")]
pub struct BotNotFound(pub String);

impl From<BotNotFound> for Error {
    fn from(error: BotNotFound) -> Self {
        Self::Config(error.to_string())
    }
}

struct ManagedBot {
    bot: TelegramBot,
    settings: BotSettings,
    commands: CommandBus,
}

/// Named bots with a default one, each with its own client, webhook secret and commands
/// (`BotsManager`).
///
/// ```
/// use laravel_telegram::{BotConfig, BotSettings, BotsManager};
///
/// let bots = BotsManager::builder()
///     .default_bot("main")
///     .bot("main", BotSettings::new(BotConfig::new("123:main")))
///     .bot("support", BotSettings::new(BotConfig::new("456:support")).webhook_secret("s3cret"))
///     .build()
///     .unwrap();
///
/// assert_eq!(bots.default_bot().config().token, "123:main");
/// assert_eq!(bots.bot("support").unwrap().config().token, "456:support");
/// assert!(bots.bot("other").is_err());
/// ```
pub struct BotsManager {
    default: String,
    bots: BTreeMap<String, ManagedBot>,
}

impl fmt::Debug for BotsManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BotsManager")
            .field("default", &self.default)
            .field("bots", &self.bots.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Builds a [`BotsManager`].
#[derive(Debug, Default)]
pub struct BotsManagerBuilder {
    default: Option<String>,
    bots: Vec<(String, BotSettings)>,
    commands: Option<CommandRegistry>,
}

impl BotsManagerBuilder {
    /// Name the default bot. Without it, the first bot added is the default.
    #[must_use]
    pub fn default_bot(mut self, name: impl Into<String>) -> Self {
        self.default = Some(name.into());
        self
    }

    /// Add a bot. A second bot with the same name replaces the first.
    #[must_use]
    pub fn bot(mut self, name: impl Into<String>, settings: BotSettings) -> Self {
        let name = name.into();
        self.bots.retain(|(existing, _)| *existing != name);
        self.bots.push((name, settings));
        self
    }

    /// Use these commands. Without it, every bot gets [`CommandRegistry::new`] (just `/help`).
    #[must_use]
    pub fn commands(mut self, registry: CommandRegistry) -> Self {
        self.commands = Some(registry);
        self
    }

    /// Build every bot's client and command bus.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when there is no bot, the default bot is missing, a client cannot be
    /// built, or a bot's commands cannot be resolved.
    pub fn build(self) -> Result<BotsManager> {
        let registry = self.commands.unwrap_or_default();
        let default = self
            .default
            .or_else(|| self.bots.first().map(|(name, _)| name.clone()))
            .ok_or_else(|| Error::Config("no Telegram bot is configured".to_owned()))?;

        let mut bots = BTreeMap::new();

        for (name, settings) in self.bots {
            let bot = TelegramBot::new(settings.config.clone())?;
            let commands = registry
                .bus_for(&name, &settings.commands)
                .map_err(|error| Error::Config(format!("commands of bot [{name}]: {error}")))?;

            bots.insert(
                name,
                ManagedBot {
                    bot,
                    settings,
                    commands,
                },
            );
        }

        if !bots.contains_key(&default) {
            return Err(BotNotFound(default).into());
        }

        Ok(BotsManager { default, bots })
    }
}

impl BotsManager {
    /// Start building a manager.
    #[must_use]
    pub fn builder() -> BotsManagerBuilder {
        BotsManagerBuilder::default()
    }

    /// The bot with this name (`bot($name)`).
    ///
    /// # Errors
    ///
    /// [`BotNotFound`] when no bot has the name.
    pub fn bot(&self, name: &str) -> Result<&TelegramBot, BotNotFound> {
        self.managed(name).map(|managed| &managed.bot)
    }

    /// The bot with this name, or the default bot for `None` (`bot(?string $name)`).
    ///
    /// # Errors
    ///
    /// [`BotNotFound`] when no bot has the name.
    pub fn get(&self, name: Option<&str>) -> Result<&TelegramBot, BotNotFound> {
        self.bot(name.unwrap_or(&self.default))
    }

    /// The default bot.
    #[must_use]
    pub fn default_bot(&self) -> &TelegramBot {
        &self.bots[&self.default].bot
    }

    /// The default bot's name (`getDefaultBotName`).
    #[must_use]
    pub fn default_name(&self) -> &str {
        &self.default
    }

    /// Every bot name, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.bots.keys().map(String::as_str)
    }

    /// Whether a bot has this name (`hasBot`).
    #[must_use]
    pub fn has_bot(&self, name: &str) -> bool {
        self.bots.contains_key(name)
    }

    /// The settings of a bot (`getBotConfig`).
    ///
    /// # Errors
    ///
    /// [`BotNotFound`] when no bot has the name.
    pub fn settings(&self, name: &str) -> Result<&BotSettings, BotNotFound> {
        self.managed(name).map(|managed| &managed.settings)
    }

    /// The command bus of a bot (`getCommandBus`).
    ///
    /// # Errors
    ///
    /// [`BotNotFound`] when no bot has the name.
    pub fn commands(&self, name: &str) -> Result<&CommandBus, BotNotFound> {
        self.managed(name).map(|managed| &managed.commands)
    }

    /// The webhook verifier of a bot, with its secret token.
    ///
    /// # Errors
    ///
    /// [`BotNotFound`] when no bot has the name.
    pub fn verifier(&self, name: &str) -> Result<WebhookVerifier, BotNotFound> {
        let secret = self.settings(name)?.webhook_secret.clone().unwrap_or_default();

        Ok(WebhookVerifier::new(secret))
    }

    fn managed(&self, name: &str) -> Result<&ManagedBot, BotNotFound> {
        self.bots.get(name).ok_or_else(|| BotNotFound(name.to_owned()))
    }

    /// Run the commands of an update received by a bot (`processCommand`, the work of
    /// `commandsHandler(true)` once the webhook update is parsed). Returns the commands that ran.
    ///
    /// # Errors
    ///
    /// An unknown bot ([`CommandError::Telegram`]) or a failing command.
    pub async fn process_update(&self, name: &str, update: &Update) -> std::result::Result<Vec<String>, CommandError> {
        let managed = self.managed(name).map_err(Error::from)?;

        managed.commands.process_update(&managed.bot, update).await
    }

    /// Poll a bot for updates and run their commands (`commandsHandler(false)`). See
    /// [`TelegramBot::poll_updates`].
    ///
    /// # Errors
    ///
    /// An unknown bot or a failing `getUpdates` call.
    pub async fn poll_updates(
        &self,
        name: &str,
        request: &TelegramUpdates,
    ) -> std::result::Result<Vec<Update>, CommandError> {
        let managed = self.managed(name).map_err(Error::from)?;

        managed.bot.poll_updates(&managed.commands, request).await
    }

    /// Register a bot's webhook with its URL, secret and allowed updates (`telegram:webhook
    /// --setup`).
    ///
    /// # Errors
    ///
    /// An unknown bot, a missing or non-HTTPS URL (a `400` [`ApiError`](crate::ApiError)), or a
    /// failing `setWebhook` call.
    pub async fn set_webhook(&self, name: &str) -> Result<()> {
        let managed = self.managed(name)?;
        let webhook = managed
            .settings
            .webhook_config()
            .ok_or_else(|| crate::content::bad_request(format!("Bot [{name}] has no webhook URL.")))?;

        if !webhook.url.starts_with("https://") {
            return Err(crate::content::bad_request("Your webhook url must start with https://"));
        }

        managed.bot.set_webhook(&webhook).await
    }

    /// Remove a bot's webhook (`removeWebhook`).
    ///
    /// # Errors
    ///
    /// An unknown bot or a failing `deleteWebhook` call.
    pub async fn remove_webhook(&self, name: &str) -> Result<()> {
        self.bot(name)?.delete_webhook(false).await
    }

    /// A bot's webhook status (`getWebhookInfo`).
    ///
    /// # Errors
    ///
    /// An unknown bot or a failing `getWebhookInfo` call.
    pub async fn webhook_info(&self, name: &str) -> Result<WebhookInfo> {
        self.bot(name)?.get_webhook_info().await
    }

    /// The bot a message goes through: a client with the message's token override, else its
    /// named bot, else the default bot.
    ///
    /// # Errors
    ///
    /// An unknown bot name, or a client that cannot be built.
    pub fn bot_for(&self, content: &TelegramContent) -> Result<TelegramBot> {
        if let Some(token) = content.get_token() {
            return self.default_bot().with_token(token);
        }

        Ok(self.get(content.get_bot())?.clone())
    }

    /// Send a message the way the notification channel does: through [`bot_for`](Self::bot_for),
    /// to the chat [`TelegramBot::deliver_content`] resolves.
    ///
    /// # Errors
    ///
    /// See [`bot_for`](Self::bot_for) and [`TelegramBot::deliver_content`].
    pub async fn deliver(&self, route: Option<&str>, content: TelegramContent) -> Result<Value> {
        self.bot_for(&content)?.deliver_content(route, content).await
    }

    /// The chat [`deliver`](Self::deliver) sends to.
    ///
    /// # Errors
    ///
    /// See [`bot_for`](Self::bot_for); [`ChannelError::MissingChatId`](crate::ChannelError) when
    /// no chat can be resolved.
    pub fn resolve_chat(&self, route: Option<&str>, content: &TelegramContent) -> Result<ChatId> {
        self.bot_for(content)?.resolve_chat(route, content)
    }
}
