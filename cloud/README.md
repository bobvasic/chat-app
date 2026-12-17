# Chat App Cloud

The optional cloud service behind Chat App's smart features:

- **Catch-up summaries** of what you missed in a channel.
- **Translation** of messages, keeping nicknames, links and code intact.
- **An assistant** that answers questions, using the conversation for context when asked.
- **Link previews** with title, description and site name. The service fetches the pages, so the sites behind the links never see your address.
- **Device tokens:** each computer gets its own token, which can be revoked.
- **Owner dashboard** at `/admin`: requests, exact AI cost, speed, errors and devices for the last day, week and month.

Every request is limited per device and recorded with its exact AI usage.

## API

All endpoints except the health check need `Authorization: Bearer <device token>`.
Errors come back as `{"error": "…"}` with a matching status code.

| Endpoint | Body | Answer |
| --- | --- | --- |
| `GET /v1/health` | | `{"ok": true, "version": "…"}` |
| `GET /v1/me` | | `{"device": "name"}` |
| `POST /v1/summarize` | `{"conversation", "lines": [{"time", "nick", "text"}], "nick", "language"}` | `{"summary"}` |
| `POST /v1/translate` | `{"text", "target"}` | `{"translation"}` |
| `POST /v1/ask` | `{"question", "conversation", "lines", "nick"}` | `{"answer"}` |
| `GET /v1/preview?url=…` | | `{"url", "title", "description", "site", "image"}`, or 204 when there is no preview |

## Development

```sh
cargo test                                              # prompts, previews, tokens, dashboard
cargo clippy --target wasm32-unknown-unknown -- -D warnings
./deploy.sh                                             # migrations, then deploy
```

The owner dashboard password is a secret named `ADMIN_PASSWORD`. Device tokens are created on the dashboard and shown once.
