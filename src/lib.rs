pub mod adapter;
use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use teloxide_core::{
    Bot,
    payloads::{
        EditMessageTextSetters, GetUpdatesSetters, SendMessageSetters, SetMessageReactionSetters,
    },
    requests::Requester,
    types::{
        AllowedUpdate, ChatId, InlineKeyboardMarkup, MessageId, ParseMode, ReactionType,
        ReplyParameters, ThreadId,
    },
};

#[derive(Clone)]
pub struct Telegram {
    bot: Bot,
    allowed: Option<HashSet<i64>>,
}

impl Telegram {
    pub fn new(token: &str, allowed: Option<&str>) -> Result<Self> {
        if token.is_empty()
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'-')
        {
            bail!("invalid Telegram bot token");
        }
        let allowed = allowed
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().parse::<i64>().context("invalid allowed chat id"))
                    .collect::<Result<HashSet<_>>>()
            })
            .transpose()?;
        if allowed.as_ref().is_some_and(HashSet::is_empty) {
            bail!("empty allowed chat list");
        }
        Ok(Self {
            bot: Bot::with_client(
                token,
                reqwest::Client::builder()
                    .timeout(Duration::from_secs(45))
                    .build()?,
            ),
            allowed,
        })
    }
    /// For mock servers; never derive this URL from tool arguments.
    pub fn with_base(mut self, base: &str) -> Self {
        self.bot = self
            .bot
            .set_api_url(reqwest::Url::parse(base).expect("invalid mock URL"));
        self
    }
    fn check_chat(&self, chat: i64) -> Result<()> {
        if self
            .allowed
            .as_ref()
            .is_some_and(|set| !set.contains(&chat))
        {
            bail!("chat is not allowed");
        }
        Ok(())
    }
    pub async fn api(&self, method: &str, body: Value) -> Result<Value> {
        let message_id = |key| -> Result<MessageId> {
            Ok(MessageId(
                integer(&body, key)?
                    .try_into()
                    .context("message id out of range")?,
            ))
        };
        let result = match method {
            "sendMessage" => {
                let mut req = self
                    .bot
                    .send_message(ChatId(integer(&body, "chat_id")?), s(&body, "text")?)
                    .parse_mode(ParseMode::Html);
                if !body["reply_markup"].is_null() {
                    req = req.reply_markup(serde_json::from_value::<InlineKeyboardMarkup>(
                        body["reply_markup"].clone(),
                    )?);
                }
                if !body["message_thread_id"].is_null() {
                    req = req.message_thread_id(ThreadId(message_id("message_thread_id")?));
                }
                if !body["reply_parameters"].is_null() {
                    req = req.reply_parameters(ReplyParameters::new(MessageId(
                        integer(&body["reply_parameters"], "message_id")?.try_into()?,
                    )));
                }
                serde_json::to_value(
                    req.await
                        .map_err(|_| anyhow::anyhow!("Telegram sendMessage failed"))?,
                )?
            }
            "editMessageText" => {
                let mut req = self
                    .bot
                    .edit_message_text(
                        ChatId(integer(&body, "chat_id")?),
                        message_id("message_id")?,
                        s(&body, "text")?,
                    )
                    .parse_mode(ParseMode::Html);
                if !body["reply_markup"].is_null() {
                    req = req.reply_markup(serde_json::from_value(body["reply_markup"].clone())?);
                }
                serde_json::to_value(
                    req.await
                        .map_err(|_| anyhow::anyhow!("Telegram editMessageText failed"))?,
                )?
            }
            "setMessageReaction" => {
                let reactions: Vec<ReactionType> =
                    serde_json::from_value(body["reaction"].clone())?;
                self.bot
                    .set_message_reaction(
                        ChatId(integer(&body, "chat_id")?),
                        message_id("message_id")?,
                    )
                    .reaction(reactions)
                    .await
                    .map_err(|_| anyhow::anyhow!("Telegram setMessageReaction failed"))?;
                json!(true)
            }
            "getUpdates" => {
                let offset: i32 = integer(&body, "offset")?
                    .try_into()
                    .context("offset out of range")?;
                let updates = self
                    .bot
                    .get_updates()
                    .offset(offset)
                    .timeout(30)
                    .allowed_updates([AllowedUpdate::Message, AllowedUpdate::CallbackQuery])
                    .await
                    .map_err(|_| anyhow::anyhow!("Telegram getUpdates failed"))?;
                serde_json::to_value(updates)?
            }
            "answerCallbackQuery" => {
                self.bot
                    .answer_callback_query(s(&body, "callback_query_id")?.to_owned().into())
                    .await
                    .map_err(|_| anyhow::anyhow!("Telegram answerCallbackQuery failed"))?;
                json!(true)
            }
            _ => bail!("unsupported Telegram method"),
        };
        Ok(result)
    }
    pub async fn call(&self, name: &str, a: Value) -> Result<Value> {
        let chat = integer(&a, "channel_id")?;
        self.check_chat(chat)?;
        match name {
            "feno_chat.upsert_status" => {
                let text = format!(
                    "<b>[#{}] {}</b>\n{}\nState: {}\nStep: {}/{}\nTool: {}\nCache: {}%",
                    esc(&truncate(s(&a, "short_code")?, 32)),
                    esc(&truncate(s(&a, "agent_id")?, 128)),
                    esc(&truncate(s(&a, "goal")?, 1500)),
                    esc(&truncate(s(&a, "state")?, 100)),
                    a["step_current"],
                    a["step_budget"],
                    esc(&truncate(a["active_tool"].as_str().unwrap_or("—"), 128)),
                    a["cache_hit_pct"]
                );
                let keyboard = if a["show_cancel_button"] == true {
                    json!({"inline_keyboard":[[{"text":"Cancel Run","callback_data":callback("c",s(&a,"run_id")?)?}]]})
                } else {
                    json!({"inline_keyboard":[]})
                };
                if let Some(id) = optional_integer(&a, "status_msg_id")? {
                    self.api("editMessageText",json!({"chat_id":chat,"message_id":id,"text":text,"parse_mode":"HTML","reply_markup":keyboard})).await?;
                    Ok(
                        json!({"thread_id":a["thread_id"].as_str().unwrap_or(&id.to_string()),"status_msg_id":id.to_string()}),
                    )
                } else {
                    let mut body = json!({"chat_id":chat,"text":text,"parse_mode":"HTML","reply_markup":keyboard});
                    apply_thread(&mut body, &a)?;
                    let msg = self.api("sendMessage", body).await?;
                    let id = msg["message_id"].as_i64().context("missing message id")?;
                    Ok(
                        json!({"thread_id":a["thread_id"].as_str().unwrap_or(&id.to_string()),"status_msg_id":id.to_string()}),
                    )
                }
            }
            "feno_chat.prompt_approval" => {
                let id = s(&a, "approval_id")?;
                let text = format!(
                    "<b>[#{}] Approval: {}</b>\n{}\n<pre>{}</pre>\n<pre>{}</pre>\nReply directly to this card with deny: &lt;reason&gt; to attach feedback",
                    esc(&truncate(s(&a, "short_code")?, 32)),
                    esc(&truncate(s(&a, "tool_name")?, 128)),
                    esc(&truncate(s(&a, "risk_summary")?, 600)),
                    esc(&truncate(s(&a, "tool_args_preview")?, 1200)),
                    esc(&truncate(a["diff_preview"].as_str().unwrap_or(""), 1200))
                );
                let mut body = json!({"chat_id":chat,"text":text,"parse_mode":"HTML","reply_markup":{"inline_keyboard":[[{"text":"✅ Approve","callback_data":callback("a",id)?},{"text":"❌ Deny","callback_data":callback("d",id)?}]]}});
                apply_thread(&mut body, &a)?;
                let msg = self.api("sendMessage", body).await?;
                Ok(
                    json!({"message_id":msg["message_id"].as_i64().context("missing message id")?.to_string()}),
                )
            }
            "feno_chat.finish_run" => {
                let text = format!(
                    "<b>[#{}] {}: {}</b>\n{}",
                    esc(&truncate(s(&a, "short_code")?, 32)),
                    esc(&truncate(s(&a, "agent_id")?, 128)),
                    esc(&truncate(s(&a, "state")?, 100)),
                    esc(&truncate(s(&a, "summary_markdown")?, 3000))
                );
                let mut body = json!({"chat_id":chat,"text":text,"parse_mode":"HTML"});
                let method = if let Some(id) = optional_integer(&a, "status_msg_id")? {
                    body["message_id"] = json!(id);
                    body["reply_markup"] = json!({"inline_keyboard":[]});
                    "editMessageText"
                } else {
                    apply_thread(&mut body, &a)?;
                    "sendMessage"
                };
                let msg = self.api(method, body).await?;
                Ok(
                    json!({"message_id":msg["message_id"].as_i64().map(|n| n.to_string()).or_else(||a["status_msg_id"].as_str().map(str::to_owned))}),
                )
            }
            "feno_chat.ack_input" => {
                let emoji = match s(&a, "reaction")? {
                    "eyes" => "👀",
                    "white_check_mark" => "✅",
                    "no_entry" => "🚫",
                    _ => bail!("unsupported reaction"),
                };
                self.api("setMessageReaction",json!({"chat_id":chat,"message_id":integer(&a,"message_id")?,"reaction":[{"type":"emoji","emoji":emoji}]})).await?;
                Ok(json!({"ok":true}))
            }
            _ => bail!("unknown tool"),
        }
    }
    pub fn normalize(&self, update: &Value) -> Option<Value> {
        if let Some(q) = update.get("callback_query") {
            let msg = q.get("message")?;
            let chat = msg["chat"]["id"].as_i64()?;
            self.check_chat(chat).ok()?;
            let actor = q["from"]["id"].as_u64()?;
            if q["from"]["is_bot"] == true {
                return None;
            }
            let data = q["data"].as_str()?;
            let (kind, id) = data.split_once(':')?;
            let id = decode_id(id)?;
            let action = match kind {
                "c" => json!({"kind":"cancel_run","run_id":id}),
                "a" | "d" => {
                    json!({"kind":"approval_decision","approval_id":id,"approved":kind=="a","note":null})
                }
                _ => return None,
            };
            return Some(
                json!({"platform":"telegram","actor_id":actor.to_string(),"channel_id":chat.to_string(),"thread_id":msg["message_thread_id"].as_i64().map(|n|format!("topic:{n}")).or_else(||msg["reply_to_message"]["message_id"].as_i64().map(|n|n.to_string())),"source_msg_id":msg["message_id"].as_i64()?.to_string(),"reply_to_msg_id":null,"action":action}),
            );
        }
        let m = update.get("message")?;
        let chat = m["chat"]["id"].as_i64()?;
        self.check_chat(chat).ok()?;
        let actor = m["from"]["id"].as_u64()?;
        if m["from"]["is_bot"] == true || !m["sender_chat"].is_null() {
            return None;
        }
        let text = m["text"].as_str()?;
        let reply = m["reply_to_message"]["message_id"]
            .as_i64()
            .map(|n| n.to_string());
        let thread = m["message_thread_id"]
            .as_i64()
            .map(|n| format!("topic:{n}"))
            .or_else(|| reply.clone());
        let trigger = text
            .strip_prefix("/feno")
            .filter(|x| x.is_empty() || x.starts_with(' ') || x.starts_with('@'));
        let action = if let Some(rest) = trigger {
            let prompt = if rest.starts_with('@') {
                rest.split_once(' ').map(|(_, p)| p).unwrap_or("")
            } else {
                rest.trim()
            };
            json!({"kind":"trigger","agent_id":null,"mode":null,"prompt":prompt})
        } else if reply.is_some() || thread.is_some() || m["chat"]["type"] == "private" {
            json!({"kind":"thread_message","text":text})
        } else {
            return None;
        };
        Some(
            json!({"platform":"telegram","actor_id":actor.to_string(),"channel_id":chat.to_string(),"thread_id":thread,"source_msg_id":m["message_id"].as_i64()?.to_string(),"reply_to_msg_id":reply,"action":action}),
        )
    }
}
fn s<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().with_context(|| format!("missing {k}"))
}
fn integer(v: &Value, k: &str) -> Result<i64> {
    v[k].as_i64()
        .or_else(|| v[k].as_str().and_then(|s| s.parse().ok()))
        .with_context(|| format!("invalid {k}"))
}
fn optional_integer(v: &Value, k: &str) -> Result<Option<i64>> {
    if v[k].is_null() {
        Ok(None)
    } else {
        integer(v, k).map(Some)
    }
}
fn apply_thread(body: &mut Value, a: &Value) -> Result<()> {
    if let Some(thread) = a["thread_id"].as_str() {
        if let Some(topic) = thread.strip_prefix("topic:") {
            body["message_thread_id"] = json!(topic.parse::<i64>().context("invalid topic id")?);
        } else {
            body["reply_parameters"] =
                json!({"message_id":thread.parse::<i64>().context("invalid reply id")?});
        }
    }
    Ok(())
}
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
pub fn callback(kind: &str, id: &str) -> Result<String> {
    if id.is_empty() || id.starts_with('~') {
        bail!("invalid callback id")
    }
    let encoded = if let Ok(u) = id.parse::<ulid::Ulid>() {
        format!("~{}", URL_SAFE_NO_PAD.encode(u.0.to_be_bytes()))
    } else {
        id.to_owned()
    };
    let data = format!("{kind}:{encoded}");
    if data.len() > 64 {
        bail!("callback data exceeds Telegram limit")
    }
    Ok(data)
}
fn decode_id(id: &str) -> Option<String> {
    if let Some(hex) = id.strip_prefix('~') {
        Some(
            ulid::Ulid(u128::from_be_bytes(
                URL_SAFE_NO_PAD.decode(hex).ok()?.try_into().ok()?,
            ))
            .to_string(),
        )
    } else {
        Some(id.to_owned())
    }
}
