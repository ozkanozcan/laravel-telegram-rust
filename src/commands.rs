//! Bot commands: the [`Command`] trait, the [`CommandBus`] that routes `/commands` of incoming
//! updates to them, the built-in [`HelpCommand`] and the [`CommandRegistry`] with global commands,
//! shared commands and command groups (the PHP SDK's `Commands` namespace and its config).
//!
//! ```
//! use laravel_telegram::commands::{CommandBus, command};
//!
//! let mut bus = CommandBus::new();
//!
//! bus.add_command(
//!     command("greet")
//!         .aliases(["hello"])
//!         .description("Greet someone")
//!         .pattern("{name} {age?: \\d+}")
//!         .handle(async |context| {
//!             let name = context.argument("name").unwrap_or("stranger").to_owned();
//!             context.reply(format!("Hello {name}!")).await?;
//!
//!             Ok(())
//!         }),
//! )
//! .unwrap();
//!
//! assert!(bus.has("greet"));
//! ```

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use regex::Regex;
use serde_json::Value;

use crate::bot::TelegramBot;
use crate::content::TelegramContent;
use crate::error::{ChannelError, Error, Result};
use crate::message::TelegramMessage;
use crate::webhook::{MessageEntity, Update};

/// Any error a command handler returns. `laravel::Error`, this crate's [`Error`] and every
/// `std::error::Error` convert into it with `?`.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// What a command handler returns.
pub type CommandResult = std::result::Result<(), BoxError>;

/// A boxed, sendable future, the return type of [`Command::handle`].
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A bot command such as `/start` (`Telegram\Bot\Commands\Command`).
///
/// Implement it on a type, or build one from a closure with [`command`].
///
/// ```
/// use laravel_telegram::commands::{BoxFuture, Command, CommandContext, CommandResult};
///
/// struct Start;
///
/// impl Command for Start {
///     fn name(&self) -> &str {
///         "start"
///     }
///
///     fn description(&self) -> &str {
///         "Start the conversation"
///     }
///
///     fn handle(&self, context: CommandContext) -> BoxFuture<'_, CommandResult> {
///         Box::pin(async move {
///             context.reply("Welcome!").await?;
///
///             Ok(())
///         })
///     }
/// }
/// ```
pub trait Command: Send + Sync + 'static {
    /// The command name without the slash, for example `start` for `/start`.
    fn name(&self) -> &str;

    /// Other names that run the command.
    fn aliases(&self) -> Vec<String> {
        Vec::new()
    }

    /// The description shown by `/help`.
    fn description(&self) -> &str {
        ""
    }

    /// The argument pattern, for example `{name} {age?}` or `{id: \d+}`. Arguments are separated
    /// by whitespace; each is optional and is `None` when it does not match. A custom regular
    /// expression follows a colon. The default argument is everything up to the next space.
    fn pattern(&self) -> &str {
        ""
    }

    /// Run the command.
    fn handle(&self, context: CommandContext) -> BoxFuture<'_, CommandResult>;
}

/// Why a command could not be registered or failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CommandError {
    /// An alias equals the name of a registered command.
    #[error("Alias [{alias}] of command [{command}] conflicts with the name of another command.")]
    AliasConflictsWithCommand {
        /// The alias.
        alias: String,
        /// The command declaring it.
        command: String,
    },
    /// An alias is already declared by another command.
    #[error("Alias [{alias}] of command [{command}] conflicts with the aliases of another command.")]
    AliasConflictsWithAlias {
        /// The alias.
        alias: String,
        /// The command declaring it.
        command: String,
    },
    /// The argument pattern does not compile.
    #[error("Invalid argument pattern of command [{command}]: {message}")]
    InvalidPattern {
        /// The command.
        command: String,
        /// What is wrong.
        message: String,
    },
    /// A name in a bot's command list is neither a command group nor a shared command.
    #[error("Unknown command group or shared command [{0}].")]
    Unknown(String),
    /// A command handler returned an error.
    #[error("Telegram command [{command}] failed: {source}")]
    Failed {
        /// The command that failed.
        command: String,
        /// The handler's error.
        #[source]
        source: BoxError,
    },
    /// A Telegram request failed, for example `getUpdates` while polling.
    #[error(transparent)]
    Telegram(#[from] Error),
}

/// What a command receives when it runs: the bot, the update, the parsed arguments and the
/// command bus.
#[derive(Clone)]
pub struct CommandContext {
    bot: TelegramBot,
    bus: CommandBus,
    update: Arc<Update>,
    name: String,
    invoked_as: String,
    entity: MessageEntity,
    arguments: Vec<(String, Option<String>)>,
}

impl fmt::Debug for CommandContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandContext")
            .field("name", &self.name)
            .field("invoked_as", &self.invoked_as)
            .field("update_id", &self.update.update_id)
            .field("arguments", &self.arguments)
            .finish_non_exhaustive()
    }
}

impl CommandContext {
    /// The bot that received the update.
    #[must_use]
    pub fn bot(&self) -> &TelegramBot {
        &self.bot
    }

    /// The command bus, for example to list the commands (`getCommandBus`).
    #[must_use]
    pub fn bus(&self) -> &CommandBus {
        &self.bus
    }

    /// The update being handled (`getUpdate`).
    #[must_use]
    pub fn update(&self) -> &Update {
        &self.update
    }

    /// The registered name of the command that runs.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name the user typed: the command name or one of its aliases.
    #[must_use]
    pub fn invoked_as(&self) -> &str {
        &self.invoked_as
    }

    /// The `bot_command` entity of this command.
    #[must_use]
    pub fn entity(&self) -> &MessageEntity {
        &self.entity
    }

    /// One parsed argument; `None` when the pattern has no such argument or it did not match
    /// (`argument`).
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<&str> {
        self.arguments
            .iter()
            .find(|(argument, _)| argument == name)
            .and_then(|(_, value)| value.as_deref())
    }

    /// Every argument of the pattern, in order, with its value (`getArguments`).
    #[must_use]
    pub fn arguments(&self) -> &[(String, Option<String>)] {
        &self.arguments
    }

    /// The chat the update came from.
    #[must_use]
    pub fn chat_id(&self) -> Option<i64> {
        self.update.chat_id()
    }

    /// The text of the message that holds the command.
    #[must_use]
    pub fn text(&self) -> &str {
        self.update
            .any_message()
            .and_then(|message| message.text.as_deref())
            .unwrap_or_default()
    }

    /// Reply in the update's chat with any message (`replyWithMessage`, `replyWithPhoto`, ...).
    /// The message's own `to` wins over the update's chat.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingChatId`] when the update has no chat, otherwise see
    /// [`TelegramBot::send_to`].
    pub async fn reply(&self, message: impl Into<TelegramContent>) -> Result<Value> {
        let message = message.into();
        let chat = message
            .get_chat_id()
            .cloned()
            .or_else(|| self.chat_id().map(Into::into))
            .ok_or(ChannelError::MissingChatId)?;

        self.bot.send_to(chat, message).await
    }

    /// Call any Bot API method with the update's chat as `chat_id` (`replyWith*` for methods
    /// without a builder, such as `sendChatAction`).
    ///
    /// # Errors
    ///
    /// See [`reply`](Self::reply).
    pub async fn reply_with(&self, method: &str, mut params: Value) -> Result<Value> {
        let chat = self.chat_id().ok_or(ChannelError::MissingChatId)?;

        if let Some(params) = params.as_object_mut() {
            params.entry("chat_id").or_insert_with(|| chat.into());
        }

        self.bot.request(method, params).await
    }

    /// Run another command with this update (`triggerCommand`). Returns whether a command ran.
    ///
    /// # Errors
    ///
    /// The other command's error.
    pub async fn trigger(&self, name: &str) -> std::result::Result<bool, CommandError> {
        self.bus
            .execute(&self.bot, Arc::clone(&self.update), name, self.entity.clone())
            .await
    }
}

/// A registered command with its compiled argument pattern.
#[derive(Clone)]
struct Entry {
    command: Arc<dyn Command>,
    matcher: Option<Arc<Matcher>>,
}

/// Routes the `/commands` of an update to the registered commands (`CommandBus`).
///
/// Cloning is cheap; clones share the commands registered before the clone.
#[derive(Clone, Default)]
pub struct CommandBus {
    commands: Vec<(String, Entry)>,
    aliases: BTreeMap<String, String>,
}

impl fmt::Debug for CommandBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandBus")
            .field("commands", &self.names().collect::<Vec<_>>())
            .field("aliases", &self.aliases)
            .finish()
    }
}

impl CommandBus {
    /// An empty bus.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a command (`addCommand`). A command with the same name is replaced.
    ///
    /// # Errors
    ///
    /// An alias that equals another command's name or alias, or a pattern that does not compile.
    pub fn add_command(&mut self, command: impl Command) -> std::result::Result<&mut Self, CommandError> {
        self.add_shared(Arc::new(command))
    }

    /// Register a command shared with other buses.
    ///
    /// # Errors
    ///
    /// See [`add_command`](Self::add_command).
    pub fn add_shared(&mut self, command: Arc<dyn Command>) -> std::result::Result<&mut Self, CommandError> {
        let name = command.name().to_owned();
        let aliases = command.aliases();
        let matcher = Matcher::new(&name, &aliases, command.pattern())
            .map_err(|message| CommandError::InvalidPattern {
                command: name.clone(),
                message,
            })?
            .map(Arc::new);

        let mut declared = HashSet::new();

        for alias in &aliases {
            if *alias == name || self.commands.iter().any(|(registered, _)| registered == alias) {
                return Err(CommandError::AliasConflictsWithCommand {
                    alias: alias.clone(),
                    command: name,
                });
            }

            let taken = self.aliases.get(alias).is_some_and(|owner| *owner != name);

            if taken || !declared.insert(alias.as_str()) {
                return Err(CommandError::AliasConflictsWithAlias {
                    alias: alias.clone(),
                    command: name,
                });
            }
        }

        self.aliases.retain(|_, owner| *owner != name);

        for alias in &aliases {
            self.aliases.insert(alias.clone(), name.clone());
        }

        let entry = Entry { command, matcher };

        match self.commands.iter_mut().find(|(registered, _)| *registered == name) {
            Some((_, existing)) => *existing = entry,
            None => self.commands.push((name, entry)),
        }

        Ok(self)
    }

    /// Register several commands (`addCommands`).
    ///
    /// # Errors
    ///
    /// See [`add_command`](Self::add_command).
    pub fn add_commands(
        &mut self,
        commands: impl IntoIterator<Item = Arc<dyn Command>>,
    ) -> std::result::Result<&mut Self, CommandError> {
        for command in commands {
            self.add_shared(command)?;
        }

        Ok(self)
    }

    /// Remove a command and its aliases (`removeCommand`).
    pub fn remove_command(&mut self, name: &str) -> &mut Self {
        self.commands.retain(|(registered, _)| registered != name);
        self.aliases.retain(|_, owner| owner != name);
        self
    }

    /// Remove several commands (`removeCommands`).
    pub fn remove_commands<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) -> &mut Self {
        for name in names {
            self.remove_command(name);
        }
        self
    }

    /// The registered command names, in registration order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.commands.iter().map(|(name, _)| name.as_str())
    }

    /// The registered commands, in registration order (`getCommands`).
    pub fn commands(&self) -> impl Iterator<Item = &Arc<dyn Command>> {
        self.commands.iter().map(|(_, entry)| &entry.command)
    }

    /// Whether a command with this name is registered.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.commands.iter().any(|(registered, _)| registered == name)
    }

    /// The command for a name or alias.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Arc<dyn Command>> {
        self.entry(name).map(|(_, entry)| &entry.command)
    }

    /// The command registered under `name`, else the command with the alias `name`.
    fn entry(&self, name: &str) -> Option<(&str, &Entry)> {
        let lookup = |name: &str| {
            self.commands
                .iter()
                .find(|(registered, _)| registered == name)
                .map(|(registered, entry)| (registered.as_str(), entry))
        };

        lookup(name).or_else(|| self.aliases.get(name).and_then(|owner| lookup(owner)))
    }

    /// The `/help` text: one `/name - description` line per command, in registration order.
    #[must_use]
    pub fn help_text(&self) -> String {
        self.commands
            .iter()
            .map(|(name, entry)| format!("/{name} - {}\n", entry.command.description()))
            .collect()
    }

    /// The commands as `BotCommand` objects for `setMyCommands`.
    #[must_use]
    pub fn bot_commands(&self) -> Vec<Value> {
        self.commands
            .iter()
            .map(|(name, entry)| serde_json::json!({ "command": name, "description": entry.command.description() }))
            .collect()
    }

    /// Run the command of every `bot_command` entity in the update's message (`handler`, called
    /// by `commandsHandler`). Unknown commands run `/help` when it is registered, like the PHP
    /// SDK. Returns the names of the commands that ran.
    ///
    /// Commands are read from new and edited messages and channel posts.
    ///
    /// # Errors
    ///
    /// The first command that fails stops the processing of the update.
    pub async fn process_update(
        &self,
        bot: &TelegramBot,
        update: &Update,
    ) -> std::result::Result<Vec<String>, CommandError> {
        let Some(message) = update.any_message() else {
            return Ok(Vec::new());
        };

        let Some(text) = message.text.as_deref() else {
            return Ok(Vec::new());
        };

        let entities: Vec<MessageEntity> = message
            .entities
            .iter()
            .filter(|entity| entity.kind == "bot_command")
            .cloned()
            .collect();

        if entities.is_empty() {
            return Ok(Vec::new());
        }

        let update = Arc::new(update.clone());
        let mut ran = Vec::new();

        for entity in entities {
            let typed = utf16_slice(text, entity.offset, Some(entity.offset + entity.length));
            let name = typed
                .strip_prefix('/')
                .unwrap_or(&typed)
                .split('@')
                .next()
                .unwrap_or_default()
                .to_owned();

            if let Some(command) = self.run(bot, Arc::clone(&update), &name, entity).await? {
                ran.push(command);
            }
        }

        Ok(ran)
    }

    /// Run the command registered under `name` (or the alias `name`) with this update
    /// (`triggerCommand`). Returns whether a command ran.
    ///
    /// # Errors
    ///
    /// The command's error.
    pub async fn trigger(
        &self,
        bot: &TelegramBot,
        update: &Update,
        name: &str,
    ) -> std::result::Result<bool, CommandError> {
        let entity = MessageEntity {
            kind: "bot_command".to_owned(),
            offset: 0,
            length: name.encode_utf16().count() + 1,
            url: None,
        };

        self.execute(bot, Arc::new(update.clone()), name, entity).await
    }

    async fn execute(
        &self,
        bot: &TelegramBot,
        update: Arc<Update>,
        name: &str,
        entity: MessageEntity,
    ) -> std::result::Result<bool, CommandError> {
        self.run(bot, update, name, entity).await.map(|ran| ran.is_some())
    }

    async fn run(
        &self,
        bot: &TelegramBot,
        update: Arc<Update>,
        typed: &str,
        entity: MessageEntity,
    ) -> std::result::Result<Option<String>, CommandError> {
        let Some((name, entry)) = self.entry(typed).or_else(|| self.entry("help")) else {
            return Ok(None);
        };

        let arguments = match &entry.matcher {
            Some(matcher) => matcher.arguments(&relevant_text(&update, &entity)),
            None => Vec::new(),
        };

        let context = CommandContext {
            bot: bot.clone(),
            bus: self.clone(),
            update,
            name: name.to_owned(),
            invoked_as: typed.to_owned(),
            entity,
            arguments,
        };

        let command = Arc::clone(&entry.command);

        command.handle(context).await.map_err(|source| CommandError::Failed {
            command: name.to_owned(),
            source,
        })?;

        Ok(Some(name.to_owned()))
    }
}

/// The part of the message that belongs to one command: from its entity to the next
/// `bot_command` entity, or to the end.
fn relevant_text(update: &Update, entity: &MessageEntity) -> String {
    let Some(message) = update.any_message() else {
        return String::new();
    };

    let text = message.text.as_deref().unwrap_or_default();
    let next = message
        .entities
        .iter()
        .filter(|other| other.kind == "bot_command" && other.offset > entity.offset)
        .map(|other| other.offset)
        .min();

    utf16_slice(text, entity.offset, next)
}

/// A substring by UTF-16 code unit offsets, the unit Telegram entities use.
fn utf16_slice(text: &str, start: usize, end: Option<usize>) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = start.min(units.len());
    let end = end.unwrap_or(units.len()).clamp(start, units.len());

    String::from_utf16_lossy(&units[start..end])
}

/// A compiled argument pattern.
struct Matcher {
    regex: Regex,
    names: Vec<String>,
}

impl Matcher {
    /// Build the PHP SDK's regular expression: the command or an alias, an optional
    /// `@botname`, whitespace, then each argument separated by optional whitespace.
    fn new(name: &str, aliases: &[String], pattern: &str) -> std::result::Result<Option<Self>, String> {
        if pattern.trim().is_empty() {
            return Ok(None);
        }

        let placeholder = Regex::new(r"\{\s*(\w+)\s*\??\s*(?::\s*(\S+)\s*)?\}").map_err(|error| error.to_string())?;

        let mut names = Vec::new();
        let mut groups = Vec::new();

        for (index, captures) in placeholder.captures_iter(pattern).enumerate() {
            names.push(captures[1].to_owned());

            let argument = captures.get(2).map_or(r"[^\x20]+", |custom| custom.as_str());
            groups.push(format!("(?P<a{index}>{argument})?"));
        }

        if names.is_empty() {
            return Ok(None);
        }

        let commands: Vec<String> = std::iter::once(name)
            .chain(aliases.iter().map(String::as_str))
            .map(regex::escape)
            .collect();

        let expression = format!(
            r"(?imx)/(?:{})(?:@\w*bot\b)?\s+{}",
            commands.join("|"),
            groups.join(r"\s*")
        );

        let regex = Regex::new(&expression).map_err(|error| error.to_string())?;

        Ok(Some(Self { regex, names }))
    }

    fn arguments(&self, text: &str) -> Vec<(String, Option<String>)> {
        let captures = self.regex.captures(text);

        self.names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let value = captures
                    .as_ref()
                    .and_then(|captures| captures.name(&format!("a{index}")))
                    .map(|found| found.as_str().to_owned());

                (name.clone(), value)
            })
            .collect()
    }
}

/// Start a command built from a closure.
#[must_use]
pub fn command(name: impl Into<String>) -> CommandBuilder {
    CommandBuilder {
        name: name.into(),
        aliases: Vec::new(),
        description: String::new(),
        pattern: String::new(),
    }
}

/// The name, aliases, description and pattern of a command built with [`command`].
#[derive(Debug, Clone)]
pub struct CommandBuilder {
    name: String,
    aliases: Vec<String>,
    description: String,
    pattern: String,
}

impl CommandBuilder {
    /// Other names that run the command.
    #[must_use]
    pub fn aliases<I, S>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.aliases = aliases.into_iter().map(Into::into).collect();
        self
    }

    /// The description shown by `/help`.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// The argument pattern, see [`Command::pattern`].
    #[must_use]
    pub fn pattern(mut self, pattern: impl Into<String>) -> Self {
        self.pattern = pattern.into();
        self
    }

    /// Finish the command with its handler.
    #[must_use]
    pub fn handle<F, Fut>(self, handler: F) -> FnCommand<F>
    where
        F: Fn(CommandContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = CommandResult> + Send + 'static,
    {
        FnCommand { spec: self, handler }
    }
}

/// A command built from a closure with [`command`].
pub struct FnCommand<F> {
    spec: CommandBuilder,
    handler: F,
}

impl<F> fmt::Debug for FnCommand<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FnCommand")
            .field("spec", &self.spec)
            .finish_non_exhaustive()
    }
}

impl<F, Fut> Command for FnCommand<F>
where
    F: Fn(CommandContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = CommandResult> + Send + 'static,
{
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn aliases(&self) -> Vec<String> {
        self.spec.aliases.clone()
    }

    fn description(&self) -> &str {
        &self.spec.description
    }

    fn pattern(&self) -> &str {
        &self.spec.pattern
    }

    fn handle(&self, context: CommandContext) -> BoxFuture<'_, CommandResult> {
        Box::pin((self.handler)(context))
    }
}

/// The built-in `/help` command (alias `/listcommands`): lists every command of the bus with its
/// description (`HelpCommand`). It also answers unknown commands.
#[derive(Debug, Clone, Copy, Default)]
pub struct HelpCommand;

impl Command for HelpCommand {
    fn name(&self) -> &str {
        "help"
    }

    fn aliases(&self) -> Vec<String> {
        vec!["listcommands".to_owned()]
    }

    fn description(&self) -> &str {
        "Get a list of available commands"
    }

    fn handle(&self, context: CommandContext) -> BoxFuture<'_, CommandResult> {
        Box::pin(async move {
            let text = context.bus().help_text();

            context.reply(TelegramMessage::create(text).normal()).await?;

            Ok(())
        })
    }
}

/// Every command of an application and which bot gets which: global commands for every bot,
/// shared commands and command groups referenced by name, and commands of one bot (the PHP SDK's
/// `commands`, `shared_commands`, `command_groups` and per-bot `commands` settings).
///
/// [`new`](Self::new) registers [`HelpCommand`] as a global command, like the PHP SDK's default
/// configuration; [`empty`](Self::empty) does not.
#[derive(Clone)]
pub struct CommandRegistry {
    global: Vec<Arc<dyn Command>>,
    shared: BTreeMap<String, Arc<dyn Command>>,
    groups: BTreeMap<String, Vec<String>>,
    bots: BTreeMap<String, Vec<Arc<dyn Command>>>,
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for CommandRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = |commands: &[Arc<dyn Command>]| -> Vec<String> {
            commands.iter().map(|command| command.name().to_owned()).collect()
        };

        f.debug_struct("CommandRegistry")
            .field("global", &names(&self.global))
            .field("shared", &self.shared.keys().collect::<Vec<_>>())
            .field("groups", &self.groups)
            .field(
                "bots",
                &self
                    .bots
                    .iter()
                    .map(|(bot, commands)| (bot, names(commands)))
                    .collect::<BTreeMap<_, _>>(),
            )
            .finish()
    }
}

impl CommandRegistry {
    /// A registry with [`HelpCommand`] as its only global command.
    #[must_use]
    pub fn new() -> Self {
        let mut registry = Self::empty();
        registry.global(HelpCommand);
        registry
    }

    /// A registry without any command.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            global: Vec::new(),
            shared: BTreeMap::new(),
            groups: BTreeMap::new(),
            bots: BTreeMap::new(),
        }
    }

    /// Add a command every bot gets (`commands`).
    pub fn global(&mut self, command: impl Command) -> &mut Self {
        self.global.push(Arc::new(command));
        self
    }

    /// Remove every global command, [`HelpCommand`] included.
    pub fn clear_global(&mut self) -> &mut Self {
        self.global.clear();
        self
    }

    /// Store a command under a key that bots and groups reference (`shared_commands`).
    pub fn shared(&mut self, key: impl Into<String>, command: impl Command) -> &mut Self {
        self.shared.insert(key.into(), Arc::new(command));
        self
    }

    /// Define a group of shared command keys and other group names (`command_groups`).
    pub fn group<I, S>(&mut self, name: impl Into<String>, members: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.groups
            .insert(name.into(), members.into_iter().map(Into::into).collect());
        self
    }

    /// Add a command to one bot only.
    pub fn bot(&mut self, bot: impl Into<String>, command: impl Command) -> &mut Self {
        self.bots.entry(bot.into()).or_default().push(Arc::new(command));
        self
    }

    /// Resolve group names and shared command keys into commands, groups recursively.
    ///
    /// # Errors
    ///
    /// [`CommandError::Unknown`] for a name that is neither.
    pub fn resolve(&self, names: &[String]) -> std::result::Result<Vec<Arc<dyn Command>>, CommandError> {
        let mut commands = Vec::new();
        let mut visiting = HashSet::new();

        for name in names {
            self.resolve_into(name, &mut commands, &mut visiting)?;
        }

        Ok(commands)
    }

    fn resolve_into(
        &self,
        name: &str,
        commands: &mut Vec<Arc<dyn Command>>,
        visiting: &mut HashSet<String>,
    ) -> std::result::Result<(), CommandError> {
        if let Some(members) = self.groups.get(name) {
            if !visiting.insert(name.to_owned()) {
                return Ok(());
            }

            for member in members {
                self.resolve_into(member, commands, visiting)?;
            }

            visiting.remove(name);

            return Ok(());
        }

        let command = self
            .shared
            .get(name)
            .ok_or_else(|| CommandError::Unknown(name.to_owned()))?;

        commands.push(Arc::clone(command));

        Ok(())
    }

    /// The command bus of one bot: the global commands, then the commands named in `names`
    /// (groups and shared keys), then the bot's own commands. A name registered twice keeps its
    /// first command.
    ///
    /// # Errors
    ///
    /// An unknown name, an alias conflict or an invalid pattern.
    pub fn bus_for(&self, bot: &str, names: &[String]) -> std::result::Result<CommandBus, CommandError> {
        let mut commands: Vec<Arc<dyn Command>> = self.global.clone();
        commands.extend(self.resolve(names)?);
        commands.extend(self.bots.get(bot).into_iter().flatten().cloned());

        let mut seen = HashSet::new();
        let mut bus = CommandBus::new();

        for command in commands {
            if seen.insert(command.name().to_owned()) {
                bus.add_shared(command)?;
            }
        }

        Ok(bus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(pattern: &str, aliases: &[&str], text: &str) -> Vec<(String, Option<String>)> {
        let aliases: Vec<String> = aliases.iter().map(|alias| (*alias).to_owned()).collect();

        Matcher::new("greet", &aliases, pattern)
            .unwrap()
            .unwrap()
            .arguments(text)
    }

    fn value(arguments: &[(String, Option<String>)], name: &str) -> Option<String> {
        arguments
            .iter()
            .find(|(argument, _)| argument == name)
            .and_then(|(_, value)| value.clone())
    }

    #[test]
    fn arguments_follow_the_pattern() {
        let parsed = arguments("{name} {age?}", &[], "/greet Taylor 33");
        assert_eq!(value(&parsed, "name").as_deref(), Some("Taylor"));
        assert_eq!(value(&parsed, "age").as_deref(), Some("33"));

        let parsed = arguments("{name} {age}", &[], "/greet Taylor");
        assert_eq!(value(&parsed, "name").as_deref(), Some("Taylor"));
        assert_eq!(value(&parsed, "age"), None);
    }

    #[test]
    fn custom_patterns_aliases_and_bot_names() {
        let parsed = arguments("{id: \\d+} {rest: .+}", &["hi"], "/HI@MyTestBot 42 and more");
        assert_eq!(value(&parsed, "id").as_deref(), Some("42"));
        assert_eq!(value(&parsed, "rest").as_deref(), Some("and more"));
    }

    #[test]
    fn a_command_without_arguments_has_none() {
        let parsed = arguments("{name}", &[], "/greet");
        assert_eq!(parsed, vec![("name".to_owned(), None)]);
    }

    #[test]
    fn invalid_patterns_are_refused() {
        assert!(Matcher::new("greet", &[], "{id: (}").is_err());
        assert!(Matcher::new("greet", &[], "").unwrap().is_none());
    }

    #[test]
    fn utf16_offsets_are_respected() {
        let text = "\u{1F600} /start now";
        assert_eq!(utf16_slice(text, 3, Some(9)), "/start");
    }
}
