use crate::Telegram;
use anyhow::Result;
use async_trait::async_trait;
use feno_plugin_sdk::chat::{
    AckInputArgs, AckResult, ChatInboundEmitter, FenoChatPlugin, FinishRunArgs, InboundChatParams,
    MessageIdResult, PromptApprovalArgs, UpsertStatusArgs, UpsertStatusResult,
};
use serde_json::{Value, json};
use std::time::Duration;

pub struct Adapter(pub Telegram);
#[async_trait]
impl FenoChatPlugin for Adapter {
    async fn start_listener(&self, emitter: ChatInboundEmitter) -> Result<()> {
        let bot = self.0.clone();
        tokio::spawn(async move {
            let mut offset = 0_i64;
            loop {
                let polled = tokio::select! { _ = emitter.closed() => return, result = bot.api("getUpdates", json!({"offset":offset,"timeout":30,"allowed_updates":["message","callback_query"]})) => result };
                match polled {
                    Ok(updates) => {
                        if let Some(updates) = updates.as_array() {
                            for update in updates {
                                if let Some(id) = update["callback_query"]["id"].as_str() {
                                    let _ = bot
                                        .api("answerCallbackQuery", json!({"callback_query_id":id}))
                                        .await;
                                }
                                if let Some(event) = bot.normalize(update)
                                    && let Ok(params) =
                                        serde_json::from_value::<InboundChatParams>(event)
                                    && emitter.emit(params).await.is_err()
                                {
                                    return;
                                }
                                if let Some(id) = update["update_id"].as_i64() {
                                    offset = offset.max(id.saturating_add(1));
                                }
                            }
                        }
                    }
                    Err(_) => tokio::time::sleep(Duration::from_secs(3)).await,
                }
            }
        });
        Ok(())
    }
    async fn upsert_status(&self, req: UpsertStatusArgs) -> Result<UpsertStatusResult> {
        convert(&self.0, "feno_chat.upsert_status", req).await
    }
    async fn prompt_approval(&self, req: PromptApprovalArgs) -> Result<MessageIdResult> {
        convert(&self.0, "feno_chat.prompt_approval", req).await
    }
    async fn finish_run(&self, req: FinishRunArgs) -> Result<MessageIdResult> {
        convert(&self.0, "feno_chat.finish_run", req).await
    }
    async fn ack_input(&self, req: AckInputArgs) -> Result<AckResult> {
        convert(&self.0, "feno_chat.ack_input", req).await
    }
}
async fn convert<I: serde::Serialize, O: serde::de::DeserializeOwned>(
    bot: &Telegram,
    name: &str,
    req: I,
) -> Result<O> {
    let result: Value = bot.call(name, serde_json::to_value(req)?).await?;
    Ok(serde_json::from_value(result)?)
}
