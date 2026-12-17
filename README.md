# Chat App

A fast, native IRC client for the Linux desktop.

![Chat App in a busy channel](docs/screenshots/channel-light.png)

## Features

- **Several networks at once**, each with its channels and private conversations in the sidebar.
- **Secure by default:** encrypted connections (TLS), logging in to your registered account when you connect (SASL), and server passwords. Servers with self-signed certificates work after you allow them.
- **Stays connected:** reconnects on its own with increasing delays, rejoins your channels and remembers them for next time.
- **Readable chat:** nickname colours, aligned columns, IRC colours and formatting, clickable links, and a highlight on messages that mention you.
- **Stays out of your way:** unread and mention counts in the sidebar, desktop notifications for mentions and private messages, and joins and parts you can hide.
- **Fast typing:** Tab completes nicknames, channels and commands; Up and Down bring back what you typed; Page Up and Page Down scroll the conversation.
- **At home on your desktop:** follows your light or dark style and accent colour, and fits narrow windows by showing one pane at a time.
- **Never floods you off the server:** long pastes are split and paced.

![Dark style](docs/screenshots/channel-dark.png)

## Install

1. Install the build tools and libraries (this asks for your password):

   ```sh
   ./scripts/install-build-deps.sh
   ```

   You also need a Rust toolchain from [rustup.rs](https://rustup.rs).

2. Build and install Chat App for your user:

   ```sh
   ./scripts/install.sh
   ```

   It goes to `~/.local`, with an entry in your applications menu. To remove it again, run `./scripts/install.sh --uninstall`.

To try it without installing, run `cargo run --release`.

## Getting started

Press **Add a Network** (or <kbd>Ctrl</kbd>+<kbd>N</kbd>), enter the server address and a nickname, and list the channels you want to join. If your nickname is registered, fill in the account name and password so Chat App logs you in when it connects.

## Commands

Type these in the message box. Anything else that starts with `/`, such as `/motd` or `/ns info`, goes to the server as it is. To send a message that starts with a slash, begin it with two: `//like this`.

| Command | What it does |
| --- | --- |
| `/join #channel [key]` | Join a channel (several: `#a,#b`) |
| `/part [#channel] [reason]` | Leave a channel, the current one by default |
| `/msg nick text` | Send a private message |
| `/query nick [text]` | Open a private conversation |
| `/me action` | Describe what you are doing |
| `/notice target text` | Send a notice |
| `/nick name` | Change your nickname |
| `/topic [#channel] [text]` | Show or change the topic |
| `/whois nick` | Show information about someone |
| `/away [message]`, `/back` | Mark yourself away, or back |
| `/invite nick [#channel]` | Invite someone |
| `/kick [#channel] nick [reason]` | Remove someone from a channel |
| `/mode [target] modes` | Change channel or user modes |
| `/ctcp nick command` | Send a CTCP request, such as `VERSION` |
| `/names [#channel]`, `/list` | List users, or channels |
| `/quote line` | Send a raw IRC command |
| `/clear`, `/close` | Clear the window, or close it (leaving the channel) |
| `/connect`, `/disconnect`, `/reconnect` | Manage the current network's connection |
| `/help` | List the commands |

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>N</kbd> | Add a network |
| <kbd>Alt</kbd>+<kbd>↑</kbd> / <kbd>Alt</kbd>+<kbd>↓</kbd> | Previous or next conversation (also <kbd>Ctrl</kbd>+<kbd>Page Up</kbd> / <kbd>Page Down</kbd>) |
| <kbd>Ctrl</kbd>+<kbd>W</kbd> | Leave the channel or close the conversation |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> | Jump to the message box |
| <kbd>Tab</kbd> | Complete a nickname, channel or command |
| <kbd>↑</kbd> / <kbd>↓</kbd> | Earlier and later lines you typed |
| <kbd>Page Up</kbd> / <kbd>Page Down</kbd> | Scroll the conversation |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Preferences |
| <kbd>Ctrl</kbd>+<kbd>Q</kbd> | Quit |

## Settings and privacy

Settings live in `~/.config/chat-app/config.toml`. Passwords are stored there in plain text, and the file can be read only by your user account. Chat App answers `VERSION` requests with its name and version only.

## Development

```sh
cargo test                                 # protocol, model and connection tests
cargo clippy --all-targets -- -D warnings  # lints
RUST_LOG=chat_app=trace cargo run          # shows the IRC traffic; passwords are hidden
```

The connection tests run the real network code against a scripted server on your machine, encrypted connections included.

| Path | Contents |
| --- | --- |
| `src/irc/` | The IRC protocol: messages, casemapping, server features, CTCP, formatting codes |
| `src/net/` | The connection: registration, capabilities, account login, flood control, reconnecting |
| `src/model.rs` | Networks, conversations and users, updated from protocol messages |
| `src/input.rs` | Commands, tab completion and splitting long messages |
| `src/config.rs` | Saved settings |
| `src/ui/` | The window |
| `tests/` | Connection tests against a local server |
