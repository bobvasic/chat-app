# Checkpoint: 17 December 2026

This file records where Chat App stands at the end of the 17 December session and how to pick the work up again.

- `master` is at `e560845` (#25) plus this file.
- Nothing is waiting in a branch or a pull request.
- To resume, read this file, then run `git log --oneline e560845..` to see anything newer.

## What Chat App is now

- **The app:** a desktop IRC client for Linux, Mac (Apple chip) and Windows, written in Rust.
- **The Chat App network:** a public IRC network run by the cloud service in `cloud/`. The app joins it in one click.
- **The RaptorLabs network:** a members-only network at `wss://irc.raptorlabs.chat`.
  - Members log in with an account name and an access key.
  - The owner manages members at `https://raptorlabs.chat/admin`.
- **The website:** `https://raptorlabs.chat` leads with **Get Chat App**, and the button matches the visitor's system.
  - `/download/windows`, `/download/mac`, `/download/linux-deb` and `/download/linux` always serve the newest release.
- **Smart features:** summaries, translation, an assistant and link previews.
- **The owner dashboard:** an overview of the cloud service.

## Live right now

| What | State |
| --- | --- |
| Release | `v0.1.0`, published 17 December 2026 with four files (below) |
| Cloud service | Runs the code of `ab32dda` (#24). Nothing in `cloud/` or `irc-proto/` has changed since. |
| Bob's machine | The app built from `e560845`, installed by `scripts/install.sh` |

| File | Size | For |
| --- | --- | --- |
| `ChatApp-Windows-Setup.exe` | 21.7 MB | Windows 10 and 11. Installs for the current user, no administrator rights needed. |
| `ChatApp-Mac-Apple-Silicon.dmg` | 19.4 MB | Macs with an Apple chip, macOS 15 or later |
| `ChatApp-Linux-amd64.deb` | 2.8 MB | Ubuntu 24.04+, Debian 13+, Linux Mint 22+ |
| `ChatApp-Linux.flatpak` | 2.8 MB | Any other Linux |

## Built on 17 December

| PR | Change |
| --- | --- |
| #8 | Chat App rebuilt as a native IRC client |
| #9, #10 | The cloud companion (summaries, translation, the assistant, link previews) and its use in the app |
| #11 | The dashboard chart always shows 14 days |
| #12 | The Chat App IRC network, run by the cloud service |
| #13 | WebSocket connections, and joining the network in one click |
| #14 | Chat history on join, which the owner can clear |
| #15 | Dashboard forms return to the dashboard |
| #16 | Quiet WebSocket connections stay open |
| #17 | Member accounts with SASL logins |
| #18 | The RaptorLabs network at raptorlabs.chat |
| #19 | The app says once which account it logged in to |
| #20 | The RaptorLabs admin page at raptorlabs.chat/admin |
| #21 | Right-click menus in the sidebar: connect, disconnect, edit and remove |
| #22 | A refused login stops reconnecting and offers Log In |
| #23 | Release builds for Windows, Mac and Linux. Each is installed and opened before it is published. |
| #24 | Get Chat App and the downloads on raptorlabs.chat |
| #25 | Publishing a release retries after a server error |

## How work ships

1. Make one small change per branch and pull request.
2. CI runs two jobs, "Desktop app" and "Cloud service". Each checks formatting, runs the lints and tests, and builds.
3. When CI is green, squash-merge the pull request and delete the branch.
4. Deploy from `master`:
   - `cloud/deploy.sh` applies the database migrations, then deploys the service. Run it only when `cloud/` or `irc-proto/` changed.
   - `scripts/install.sh` installs the app on Bob's machine.
5. When behaviour changes, update the README in the same pull request.

Rules:

- Deploying the service restarts both networks and disconnects everyone. The app reconnects by itself, but don't redeploy code that hasn't changed.
- Public text never names the companies or frameworks behind Chat App. That covers READMEs, docs in this repository, the website and error messages. Code may name them.

## Releasing a new version

1. Raise `version` in `Cargo.toml` in a pull request, and merge it.
2. Tag `master` with the same version, then push the tag, for example `git tag v0.2.0 && git push origin v0.2.0`.
3. The Release workflow builds the four files, installs and opens each one on its own system, and then publishes the release. The screenshots are saved with the run.
   - If publishing fails, the workflow retries up to three times and clears any half-made draft between tries.
4. The website offers the new version immediately, because its download links always point at the newest release.

## Known limits

- **Unsigned builds:** the first time someone opens Chat App, the system warns them.
  - On Windows, the warning says Windows protected the PC. Choose **More info → Run anyway**.
  - On a Mac, macOS says it can't check the app. Choose **System Settings → Privacy & Security → Open Anyway**.
  - The website explains both steps.
  - Signing removes the warnings, but it needs an Apple Developer ID and a Windows code-signing certificate.
- **No Intel Mac build:** the libraries Chat App needs are no longer published ready-built for Intel Macs, and building them from source takes hours per release.
- **WebSocket only:** both networks are reached over secure WebSocket (`wss://`). Chat App can connect, but classic IRC clients that only use plain TCP can't.
- **Config saved on exit:** the app writes its whole `config.toml` when it closes, so edit that file only while the app is closed.

## Open

**Waiting on Bob:** an Apple Developer ID and a Windows code-signing certificate, for signed builds. Nothing else is open.

**Ideas, not started:**

- A browser version at raptorlabs.chat, for phones and for people who can't install the app
- End-to-end encryption between Chat App users
- Saved direct-message history for members
- Accounts on the public Chat App network
- A plain-TCP entrance for classic IRC clients
- Single sign-on in front of the admin pages

## Checking the work

- **Tests and lints:** run `cargo test --workspace` (144 tests) and `cargo test` in `cloud/` (102 tests), plus the lints in the Development section of each README.
- **Window changes:** run the real app on a virtual display against a local test server, and look at the screenshots.
- **Website changes:** run the service locally and open each page as each system would, in light and dark.
- **Secrets:** admin logins, keys and account details live in `cloud/PRIVATE-NOTES.md` on Bob's machine. The file is git-ignored; never commit it.
