use ::laravel::config::{Config, Env};
use ::laravel::container::Registrar;
use ::laravel::foundation::ServiceProvider;

use crate::bot::TelegramBot;
use crate::integration::config::{TelegramBotsConfig, TelegramConfig};
use crate::integration::webhook::TelegramWebhookConfig;

/// Registers the `telegram` config sections, the [`TelegramBot`] and [`BotsManager`](crate::BotsManager) singletons,
/// and the `telegram:test`, `telegram:webhook` and `telegram:poll` commands.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_telegram::TelegramServiceProvider);
/// })
/// ```
///
/// Resolve the default bot anywhere with `laravel::resolve::<TelegramBot>().await?` or
/// `Inject<TelegramBot>`, and every bot with `Inject<BotsManager>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TelegramServiceProvider;

impl ServiceProvider for TelegramServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(async |app| {
            let settings = app.config().section::<TelegramConfig>();

            Ok(TelegramBot::new(settings.bot_config())?)
        });

        app.singleton(async |app| {
            let config = app.config();
            let telegram = config.section::<TelegramConfig>();
            let bots = config.section::<TelegramBotsConfig>();

            Ok(bots.manager(telegram, config.get::<TelegramWebhookConfig>())?)
        });

        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
