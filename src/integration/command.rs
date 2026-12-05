use ::laravel::console::{Console, command};
use ::laravel::container::Inject;

use super::events::TelegramUpdateReceived;
use crate::bot::TelegramBot;
use crate::manager::BotsManager;
use crate::message::{ChatId, TelegramMessage};
use crate::updates::TelegramUpdates;
use crate::webhook::WebhookInfo;

const DEFAULT_TEST_MESSAGE: &str =
    "\u{2705} <b>Laravel Telegram Notifier</b>\nYour bot is configured correctly and ready to send notifications.";

/// Send a test message to verify your Telegram bot configuration.
#[command("telegram:test")]
pub async fn telegram_test(
    /// Override the chat_id from config.
    #[arg(long = "chat_id")]
    chat_id: Option<String>,
    /// Custom test message.
    #[arg(long)]
    message: Option<String>,
    console: &mut Console,
    bot: Inject<TelegramBot>,
) -> u8 {
    console.info("Testing Telegram bot connection...");

    match bot.get_me().await {
        Ok(me) => {
            console.new_line();
            console.line(format!(
                "Bot Username: @{}",
                me.username.as_deref().unwrap_or("unknown")
            ));
            console.line(format!(
                "Bot Name: {}",
                if me.first_name.is_empty() {
                    "unknown"
                } else {
                    &me.first_name
                }
            ));
            console.line(format!("Bot ID: {}", me.id));
            console.new_line();
        }
        Err(error) => {
            console.error(format!("Could not connect to Telegram API: {error}"));

            return 1;
        }
    }

    let chat_id = chat_id
        .filter(|chat_id| !chat_id.is_empty())
        .map(|chat_id| ChatId::parse(&chat_id))
        .or_else(|| bot.config().chat_id.clone());

    let Some(chat_id) = chat_id else {
        console.warn(
            "No chat_id provided. Set TELEGRAM_CHAT_ID in your .env or pass --chat_id option. Skipping message send.",
        );

        return 0;
    };

    let text = message
        .filter(|message| !message.is_empty())
        .unwrap_or_else(|| DEFAULT_TEST_MESSAGE.to_owned());

    match bot
        .send_message(chat_id.clone(), TelegramMessage::create(text).html())
        .await
    {
        Ok(_) => {
            console.success(format!("Test message sent to chat_id [{chat_id}] successfully!"));

            0
        }
        Err(error) => {
            console.error(format!("Failed to send test message: {error}"));

            1
        }
    }
}

/// Ease the process of setting up and removing webhooks.
#[command("telegram:webhook")]
pub async fn telegram_webhook(
    /// The bot name, the default bot when omitted.
    bot: Option<String>,
    /// Perform the actions on all your bots.
    #[arg(long)]
    all: bool,
    /// Register the webhook URL, secret and allowed updates with Telegram.
    #[arg(long)]
    setup: bool,
    /// Remove the webhook from Telegram.
    #[arg(long)]
    remove: bool,
    /// Show the webhook status Telegram reports.
    #[arg(long)]
    info: bool,
    console: &mut Console,
    bots: Inject<BotsManager>,
) -> u8 {
    let names: Vec<String> = if all {
        bots.names().map(str::to_owned).collect()
    } else {
        let name = bot.unwrap_or_else(|| bots.default_name().to_owned());

        if !bots.has_bot(&name) {
            console.warn(format!("Bot [{name}] is not configured."));
            console.warn("You must specify a proper bot name or configure one.");
            console.info("Omitting the bot name will fall back to the default bot.");

            return 1;
        }

        vec![name]
    };

    if !setup && !remove && !info {
        console.warn("Nothing to do: pass --setup, --remove or --info.");

        return 1;
    }

    let mut status = 0;

    for name in &names {
        if setup {
            console.info(format!("Setting up webhook for [{name}]..."));

            match bots.set_webhook(name).await {
                Ok(()) => console.success("Success: Your webhook has been set!"),
                Err(error) => {
                    console.error(format!("Your webhook could not be set: {error}"));
                    status = 1;
                }
            }
        }

        if remove {
            let confirmed = console
                .confirm(format!("Are you sure you want to remove the webhook for {name}?"))
                .default(false)
                .await
                .unwrap_or(false);

            if confirmed {
                console.info("Removing webhook...");

                match bots.remove_webhook(name).await {
                    Ok(()) => console.success("Webhook removed successfully!"),
                    Err(error) => {
                        console.error(format!("Webhook removal failed: {error}"));
                        status = 1;
                    }
                }
            }
        }

        if info {
            match bots.webhook_info(name).await {
                Ok(webhook) => {
                    console.line(format!("Bot: {name}"));
                    console.table(["Key", "Info"], info_rows(&webhook));
                }
                Err(error) => {
                    console.error(format!("Could not get the webhook info: {error}"));
                    status = 1;
                }
            }
        }
    }

    status
}

fn info_rows(info: &WebhookInfo) -> Vec<[String; 2]> {
    let yes_no = |value: bool| if value { "Yes" } else { "No" }.to_owned();
    let optional = |value: Option<String>| value.unwrap_or_default();

    vec![
        ["Url".to_owned(), info.url.clone()],
        ["Has Custom Certificate".to_owned(), yes_no(info.has_custom_certificate)],
        ["Pending Update Count".to_owned(), info.pending_update_count.to_string()],
        ["Ip Address".to_owned(), optional(info.ip_address.clone())],
        [
            "Last Error Date".to_owned(),
            optional(info.last_error_date.map(|date| date.to_string())),
        ],
        [
            "Last Error Message".to_owned(),
            optional(info.last_error_message.clone()),
        ],
        [
            "Max Connections".to_owned(),
            optional(info.max_connections.map(|connections| connections.to_string())),
        ],
        [
            "Allowed Updates".to_owned(),
            info.allowed_updates.clone().unwrap_or_default().join("\n"),
        ],
    ]
}

/// Receive updates with long polling, run the bot's commands and dispatch TelegramUpdateReceived
/// for each update, until stopped.
#[command("telegram:poll", long_running)]
pub async fn telegram_poll(
    /// The bot name, the default bot when omitted.
    bot: Option<String>,
    /// Poll once and exit.
    #[arg(long)]
    once: bool,
    /// Seconds to wait for updates in each request (default 25, 0 with --once; keep it below TELEGRAM_TIMEOUT).
    #[arg(long)]
    timeout: Option<u32>,
    console: &mut Console,
    bots: Inject<BotsManager>,
) -> u8 {
    let name = bot.unwrap_or_else(|| bots.default_name().to_owned());

    if !bots.has_bot(&name) {
        console.warn(format!("Bot [{name}] is not configured."));

        return 1;
    }

    let request = TelegramUpdates::create().timeout(timeout.unwrap_or(if once { 0 } else { 25 }));

    loop {
        match bots.poll_updates(&name, &request).await {
            Ok(updates) if !updates.is_empty() => {
                console.info(format!("Processed {} update(s) for [{name}].", updates.len()));

                for update in updates {
                    let event = TelegramUpdateReceived {
                        bot: name.clone(),
                        update,
                    };

                    if let Err(error) = ::laravel::event::dispatch(event).await {
                        console.error(format!("A TelegramUpdateReceived listener failed: {error}"));
                    }
                }
            }
            Ok(_) => {}
            Err(error) => {
                console.error(format!("Polling failed: {error}"));

                if once {
                    return 1;
                }

                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        }

        if once {
            return 0;
        }
    }
}
