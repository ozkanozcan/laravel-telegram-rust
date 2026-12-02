use ::laravel::config::{Config, Env};
use ::laravel::container::Registrar;
use ::laravel::foundation::ServiceProvider;

use crate::bot::TelegramBot;
use crate::integration::config::TelegramConfig;

/// Registers the `telegram` config section, the [`TelegramBot`] singleton and `telegram:test`.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_telegram::TelegramServiceProvider);
/// })
/// ```
///
/// Resolve the bot anywhere with `laravel::resolve::<TelegramBot>().await?` or `Inject<TelegramBot>`.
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

        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
