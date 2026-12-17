# Chat App Cloud

The cloud service behind the Chat App network, private networks and Chat App's smart features:

- **The Chat App network:** an IRC network at `wss://<service>/irc`, for Chat App and any client that speaks IRC over WebSocket.
- **Private networks:** members-only IRC networks on their own domains, like the RaptorLabs network at `wss://irc.raptorlabs.chat`, each with its own members, channels and history.
- **Catch-up summaries** of what you missed in a channel.
- **Translation** of messages, keeping nicknames, links and code intact.
- **An assistant** that answers questions, using the conversation for context when asked.
- **Link previews** with title, description and site name. The service fetches the pages, so the sites behind the links never see your address.
- **Device tokens:** each computer gets its own token, which can be revoked.
- **Owner dashboard** at `/admin` (sign-in attempts are limited per address): who is on each network and its busiest channels, with a button to clear a channel's history; each private network's members, with buttons to add one (their access key is shown once), give a new key, make an operator and remove; then requests, exact AI cost, speed, errors and devices for the last day, week and month.

Every request is limited per device and recorded with its exact AI usage.

## The network

`GET /irc` with a WebSocket upgrade connects an IRC client. It follows the IRCv3
WebSocket transport: the `text.ircv3.net` and `binary.ircv3.net` subprotocols, one IRC
line per message. Anyone can connect; no device token is needed.

- **Protocol:** registration with `CAP LS 302`, channels with modes `+biklmnstov`,
  private messages, `WHO`, `WHOIS`, `LIST`, `AWAY`, `INVITE`, `KICK` and operators,
  plus the IRCv3 capabilities `message-tags`, `server-time`, `echo-message`, `batch`,
  `away-notify`, `extended-join`, `multi-prefix`, `userhost-in-names`, `invite-notify`,
  `setname`, `cap-notify` and `draft/chathistory`.
- **History:** channel messages are kept for 90 days. Members read them with
  `CHATHISTORY`. Private messages are not stored.
- **Channels** remember their topic, modes and bans for 30 days after the last person
  leaves. `#chat-app` always exists and nobody owns it.
- **Privacy:** hostmasks show a keyed hash instead of each visitor's address.
- **Limits:** new connections per address per minute, five connections per address,
  and flood control on every connection.
- **Staying connected:** idle connections cost nothing and stay open, and the server
  keeps everyone connected through most updates.

## Private networks

A private network is a members-only network on its own domain. Each one is listed by id
in the deployment's `NETWORKS` setting, with its name, its server's host name, the host
names that serve it, its lobby channel and topic, and how many days of history it keeps.
Its domains are added to the deployment's routes.

- **Members only:** the owner adds members on the dashboard and gets each one's access
  key, shown once. Members log in with SASL PLAIN (account name and access key), or with
  `PASS <account>:<key>` in apps without SASL. Anyone else is turned away before they can
  see anything, and three wrong keys close the connection.
- **Keys** are 256-bit random secrets, stored only as SHA-256 digests. A new key, or
  removing a member, ends that member's open sessions at once.
- **Names:** a member's nickname is their account name, or it with a suffix after `_` or
  `|`, like `bob_laptop`, so nobody can pose as another member. Joins and `WHOIS` show
  the account.
- **Privacy:** members' hosts read `<network>/<account>`, never an address. Channel
  history is kept for 30 days; private messages are never stored.
- **Operators** are chosen on the dashboard. There is no operator password.
- **Separate:** every network has its own storage. Nothing is shared with the public
  network or between private networks.
- **Its own admin page** at `/admin` on its domain (for RaptorLabs,
  `https://raptorlabs.chat/admin`): that network's members and channels with the same
  buttons as the owner dashboard, and nothing about other networks. It has its own user
  name and password, set as the secret `NETWORK_ADMIN_<ID>`; without it the page is off.
- **Its domain** serves the network's WebSocket address, its admin page, and a page for
  browsers that offers Chat App and says how to connect. The page leads with a download
  button for the visitor's computer (Windows, Mac or Linux, read from the browser),
  first-run steps, and the other downloads. `/download/<name>` (`windows`, `mac`,
  `mac-intel`, `linux-deb`, `linux`) passes the latest release's file through under the
  domain's own address; a Mac browser that reports an Intel processor gets the Intel
  build. Nothing else is served there.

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
cargo test                                              # network, prompts, previews, tokens, dashboard
cargo clippy --target wasm32-unknown-unknown -- -D warnings
./deploy.sh                                             # migrations, then deploy
```

Secrets:

| Name | Purpose |
| --- | --- |
| `ADMIN_PASSWORD` | Owner dashboard password. Device tokens are created on the dashboard and shown once. |
| `NETWORK_ADMIN_<ID>` | Optional, per private network, like `NETWORK_ADMIN_RAPTORLABS`: `user:password` for its own admin page at `/admin` on its domain. |
| `IRC_CLOAK_KEY` | Key for the hashes that hide visitors' addresses, different on every network. Changing it changes every cloak. |
| `IRC_OPER_PASSWORD` | Lets the owner become a network operator with `/oper admin <password>`. |
| `IRC_PASSWORD` | Optional. When set, the network asks every client for this password. |
