# feno-mcp-telegram

Stateless Telegram Bot API ChatOps adapter for fenod. It uses outbound long polling; no inbound port or local database is needed. Configure `TELEGRAM_BOT_TOKEN` and optionally `TELEGRAM_ALLOWED_CHAT_IDS` as comma-separated numeric chat IDs. Supply these only to the host-side plugin process, and configure fenod chat RBAC using immutable Telegram numeric user IDs. Disable Telegram bot privacy mode if group thread messages must be received. Only one poller may use a bot token at a time.

`/feno <prompt>` starts a run. Reply to run messages or approval cards to steer; reply `deny: <reason>` to an approval card for feedback. Forum topics use `topic:<numeric-id>` internally; non-topic thread IDs represent reply-to message IDs. Approval and cancel buttons carry bounded callback data. Telegram may reject reactions unavailable in the chat. The adapter does not expose LLM-visible tools; `--tools-json` prints the four reserved orchestrator tool schemas without a token; they are not LLM-visible.

Telegram only includes the immediately quoted message in a reply, so reply directly to the status or approval card for reliable routing; arbitrarily nested replies cannot always be mapped to a run without persistent state.

Build and test with `cargo test --locked` and `cargo build --release --locked`. Tests use synthetic credentials and a local mocked API only.

## Container or native binary

Build locally with rootless Podman (or replace `podman` with `docker`). The first command after the build checks the schema without any credentials.

```sh
podman build -t localhost/feno-mcp-telegram:local .
podman run --rm --network=none localhost/feno-mcp-telegram:local --tools-json
# Export the variables described above before launching the connector.
podman run --rm -i --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --env TELEGRAM_BOT_TOKEN \
  localhost/feno-mcp-telegram:local
```

Use `-i` without a TTY: MCP JSON-RPC uses stdin and stdout. The image runs as UID 65532. Pass secrets by environment variable name at runtime, never as build arguments.

For a release with a published image, `feno plugin install telegram --method container` and `feno plugin enable telegram --agent <agent-id> --method container` select the catalog's pinned GHCR image. Use `--method binary` for a native archive. Both modes expose the same tools and require the same host policy. See the [catalog guide](https://github.com/fenocroft/feno-plugins#native-and-container-delivery).
