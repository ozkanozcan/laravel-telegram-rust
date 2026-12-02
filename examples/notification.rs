//! Sends a Telegram notification through the `telegram` channel.
//!
//! ```shell
//! TELEGRAM_BOT_TOKEN=123:abc TELEGRAM_CHAT_ID=-1001234567 cargo run --example notification
//! ```
//!
//! In a real application the provider is registered in `src/app.rs` and notifications are sent
//! from handlers or jobs; this example boots a minimal application and sends one directly.

use laravel::Application;
use laravel::notification;
use laravel::notification::Receives;
use laravel_telegram::{Telegram, TelegramMessage, TelegramServiceProvider};

/// A notifiable. Real applications usually implement `Receives<Telegram>` on their `User` model.
struct Operator {
    telegram_chat_id: Option<String>,
}

impl Receives<Telegram> for Operator {
    fn route(&self) -> Option<String> {
        self.telegram_chat_id.clone()
    }
}

struct DeploymentFinished {
    environment: &'static str,
    url: &'static str,
}

#[notification]
impl DeploymentFinished {
    #[via(Telegram)]
    fn telegram(&self, _operator: &Operator) -> TelegramMessage {
        TelegramMessage::create(format!("<b>Deployed</b> to {}", self.environment))
            .html()
            .button("Open site", self.url)
            .silent()
    }
}

#[tokio::main]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(TelegramServiceProvider);
        })
        .create();

    // `Telegram::DEFAULT_ROUTE` sends to TELEGRAM_CHAT_ID when no per-user chat is stored.
    let operator = Operator {
        telegram_chat_id: Some(Telegram::DEFAULT_ROUTE.to_owned()),
    };

    app.scope(async || {
        notification::to(&operator)
            .send(DeploymentFinished {
                environment: "production",
                url: "https://example.com",
            })
            .await
    })
    .await?;

    println!("Notification sent.");

    Ok(())
}
