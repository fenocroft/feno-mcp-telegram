# feno-mcp-telegram

Stateless Telegram Bot API ChatOps adapter for fenod. It uses outbound long polling; no inbound port or local database is needed. Configure `TELEGRAM_BOT_TOKEN` and optionally `TELEGRAM_ALLOWED_CHAT_IDS` as comma-separated numeric chat IDs. Supply these only to the host-side plugin process, and configure fenod chat RBAC using immutable Telegram numeric user IDs. Disable Telegram bot privacy mode if group thread messages must be received. Only one poller may use a bot token at a time.

`/feno <prompt>` starts a run. Reply to run messages or approval cards to steer; reply `deny: <reason>` to an approval card for feedback. Forum topics use `topic:<numeric-id>` internally; non-topic thread IDs represent reply-to message IDs. Approval and cancel buttons carry bounded callback data. Telegram may reject reactions unavailable in the chat. The adapter does not expose LLM-visible tools; `--tools-json` prints the four reserved orchestrator tool schemas without a token; they are not LLM-visible.

Telegram only includes the immediately quoted message in a reply, so reply directly to the status or approval card for reliable routing; arbitrarily nested replies cannot always be mapped to a run without persistent state.

Build and test with `cargo test --locked` and `cargo build --release --locked`. Tests use synthetic credentials and a local mocked API only.
