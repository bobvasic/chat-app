# Chat App

A fast, native IRC client for Linux, Mac and Windows.

![Chat App in a busy channel](docs/screenshots/channel-light.png)

## Features

- **Its own network:** with the cloud service, **Join the Chat App Network** connects you in one click and opens `#chat-app`. Anyone with the address can join from Chat App or any client that speaks IRC over WebSocket.
- **Private networks:** the cloud service also runs members-only networks on their own domains, such as the RaptorLabs network at `wss://irc.raptorlabs.chat`. The owner adds members and hands out their access keys; nobody else gets in.
- **Several networks at once**, each with its channels and private conversations in the sidebar.
- **Secure by default:** encrypted connections (TLS), logging in to your registered account when you connect (SASL), and server passwords. Servers with self-signed certificates work after you allow them.
- **Any network, any way in:** classic IRC servers by name and port, and servers you reach over WebSocket by address (`wss://example.org/irc`).
- **Stays connected:** reconnects on its own with increasing delays, rejoins your channels and remembers them for next time. When a server turns the login away (a members-only network without your account, a rejected access key or a wrong server password), Chat App stops trying instead of knocking again and again, and a **Log In** button asks for the right details and connects with them.
- **Nothing missed:** on networks that keep history, such as the Chat App network, joining a channel shows the recent conversation, and after a reconnect you get exactly what was said while you were away. History takes its place by time and never counts as unread.
- **Readable chat:** nickname colours, aligned columns, IRC colours and formatting, clickable links, and a highlight on messages that mention you.
- **Stays out of your way:** unread and mention counts in the sidebar, desktop notifications for mentions and private messages, and joins and parts you can hide.
- **Fast typing:** Tab completes nicknames, channels and commands; Up and Down bring back what you typed; Page Up and Page Down scroll the conversation.
- **At home on your desktop:** follows your light or dark style and accent colour, and fits narrow windows by showing one pane at a time.
- **Never floods you off the server:** long pastes are split and paced.
- **Smart features** with the optional cloud service: catch-up summaries of what you missed, translation both ways, an assistant that knows the conversation, and link previews.

![Dark style](docs/screenshots/channel-dark.png)

## Install

Download Chat App from the [latest release](https://github.com/bobvasic/chat-app/releases/latest):

| Computer | File |
| --- | --- |
| Windows 10 or 11 | `ChatApp-Windows-Setup.exe` |
| Mac with an Apple chip, macOS 15 or later | `ChatApp-Mac-Apple-Silicon.dmg` |
| Mac with an Intel processor, macOS 15 or later | `ChatApp-Mac-Intel.dmg` |
| Ubuntu 24.04+, Debian 13+, Linux Mint 22+ | `ChatApp-Linux-amd64.deb` |
| Any other Linux | `ChatApp-Linux.flatpak` |

- **Windows:** open the installer. If Windows says it protected your PC, choose **More info**, then **Run anyway**.
- **Mac:** open the disk image and drag Chat App onto Applications. The first time you open it, macOS may say it can't check the app: open **System Settings → Privacy & Security** and choose **Open Anyway**.
- **Ubuntu, Debian, Mint:** open the file to install it, or run `sudo apt install ./ChatApp-Linux-amd64.deb`.
- **Other Linux:** open the file with your software center, or run `flatpak install ChatApp-Linux.flatpak`.

Each release is built and opened once on every system before it is published (see [`packaging/`](packaging/) and the release workflow); pushing a tag such as `v0.2.0` makes a new one.

### Build it yourself on Linux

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

With the cloud service set up (see below), press **Join the Chat App Network** on the welcome page or in the main menu. Chat App adds the network, connects with your user name as nickname and opens `#chat-app`.

For any other network, press **Add a Network** (or <kbd>Ctrl</kbd>+<kbd>N</kbd>, <kbd>⌘</kbd>+<kbd>N</kbd> on a Mac), enter the server address and a nickname, and list the channels you want to join. The address is a server name such as `irc.libera.chat`, or a full `wss://` address for servers you reach over WebSocket. If your nickname is registered, or the network is for members only, fill in the account name and password (for a private network, your access key) so Chat App logs you in when it connects. If you leave them out, or the server doesn't accept them, the conversation shows why and a **Log In** button where you enter them.

Right-click a network in the sidebar to connect, disconnect or reconnect it, edit it, or remove it from Chat App; right-click a channel or private conversation to clear its messages, leave or close it. These menus act on the row you click, whichever conversation is open. Two networks with the same name, like two accounts on one server, are told apart by nickname.

## Smart features

The optional cloud service (see [`cloud/`](cloud/README.md)) hosts the Chat App network and private networks, and with it Chat App can also:

- **Catch you up:** press the ✦ button in a channel, or type `/summary`, for a short summary of the messages you missed. The points that mention you come first.
- **Translate:** `/translate` translates the last message into your language. `/translate German good morning` puts the German translation in the message box so you can check it before sending. You can also right-click selected text and choose **Translate Selection**.
- **Answer questions:** `/ai what did they decide?` asks the assistant, which sees the recent conversation.
- **Preview links:** a line under each link shows the page's title and description. The service fetches the page, so the site never sees your address.

To turn them on, open **Preferences**, enter the service address and your device token under **Cloud**, press ✓ on each field, and use **Test** to check the connection. Your language for summaries and translations is set there too.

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
| `/summary [count]` | Summarize what you missed (cloud) |
| `/translate [language] [text]` | Translate the last message, or your text before sending (cloud) |
| `/ai question` | Ask the assistant about anything, or about the conversation (cloud) |
| `/help` | List the commands |

## Keyboard shortcuts

On a Mac, use <kbd>⌘</kbd> where this table says <kbd>Ctrl</kbd>.

| Keys | Action |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>N</kbd> | Add a network |
| <kbd>Alt</kbd>+<kbd>↑</kbd> / <kbd>Alt</kbd>+<kbd>↓</kbd> | Previous or next conversation (also <kbd>Ctrl</kbd>+<kbd>Page Up</kbd> / <kbd>Page Down</kbd>) |
| <kbd>Ctrl</kbd>+<kbd>W</kbd> | Leave the channel or close the conversation |
| <kbd>Menu</kbd> or <kbd>Shift</kbd>+<kbd>F10</kbd> | Open the menu of the network or conversation selected in the sidebar (also right-click, or press and hold) |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> | Jump to the message box |
| <kbd>Tab</kbd> | Complete a nickname, channel or command |
| <kbd>↑</kbd> / <kbd>↓</kbd> | Earlier and later lines you typed |
| <kbd>Page Up</kbd> / <kbd>Page Down</kbd> | Scroll the conversation |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Preferences |
| <kbd>Ctrl</kbd>+<kbd>Q</kbd> | Quit |

## Settings and privacy

Settings live in `~/.config/chat-app/config.toml`. Passwords and the device token are stored there in plain text, and the file can be read only by your user account. Chat App answers `VERSION` requests with its name and version only.

The smart features send the cloud service only what each one needs: the messages to summarize, the text to translate, or your question with the recent conversation, each when you ask for it. While link previews are on, the links in incoming messages are sent too; you can turn them off under **Cloud**. Nothing is sent while the cloud service is not set up.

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
| `src/cloud.rs` | Client for the cloud service |
| `src/ui/` | The window |
| `tests/` | Connection and cloud-client tests against local servers |
| `cloud/` | The optional cloud service: summaries, translation, the assistant, link previews and the owner dashboard |
