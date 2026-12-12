use anyhow::{Context, Result};
use feno_mcp_telegram::{Telegram, adapter::Adapter};

#[tokio::main]
async fn main() -> Result<()> {
    if feno_plugin_sdk::handle_tools_json(feno_plugin_sdk::chat::tools)? {
        return Ok(());
    }
    feno_plugin_sdk::init_tracing();
    let token = std::env::var("TELEGRAM_BOT_TOKEN").context("TELEGRAM_BOT_TOKEN is required")?;
    let allowed = std::env::var("TELEGRAM_ALLOWED_CHAT_IDS").ok();
    let bot = Telegram::new(&token, allowed.as_deref())?;
    feno_plugin_sdk::serve_chat(Adapter(bot)).await?;
    Ok(())
}
