# Conclave

A native desktop workspace for AI agents, built in Rust with GPUI Kit and GPUI Fast. Manage your ChatGPT Dot accounts, conversations and groups from one place.

## Features

- Direct and group conversations, with one active conversation owner per agent.
- ChatGPT Dot and separate Native App-Server mode.
- Local history, Markdown rendering, search, prompt templates and delivery journal.
- Reviewed image and file attachments, local previews and transcript export.
- Local prompt schedules, workspace tools and optional encrypted credential storage.

Other provider adapters are experimental. Linux is the primary desktop target.

## Build

Requires Rust, a C toolchain and native Linux GUI development libraries.

On Debian or Ubuntu:

```sh
sudo apt-get install build-essential pkg-config libfontconfig1-dev libfreetype6-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libudev-dev libgl1-mesa-dev
cargo build --release --locked
cargo run --locked
```

For the command-line interface:

```sh
cargo run --locked --no-default-features --bin conclavectl -- status
cargo test --locked --no-default-features
```

Linux distribution uses AppImage, with an experimental manual Bundle build artifact (static validation only). See [the packaging instructions](packaging/linux/README.md).

## Data and credentials

Conversations and settings are stored locally. Existing workspaces from earlier versions remain accessible; set `CONCLAVE_DATA_PATH` to select a different workspace. Credentials are session-only unless explicitly saved to the encrypted vault. Workspaces in the same directory share `credentials.vault`; use separate directories for independent or parallel installations, not just different JSON filenames. Use the same absolute `CONCLAVE_DATA_PATH` when selecting a workspace in both the GUI and CLI; relative paths depend on the working directory. Before switching versions, close all Conclave and conclavectl processes using the workspace, then back up its actual directory, including the encrypted vault if present. Older versions may reject workspaces containing newer data fields; restore a compatible backup before downgrading. Review a remote action before sending; an uncertain delivery is not automatically retried.

The ChatGPT Dot integration is experimental. Local tests use synthetic fixtures rather than real accounts. This is not an official OpenAI application.

## License

[MIT](LICENSE). Based on portions of [BotArk](https://github.com/qybaihe/botark); see [NOTICE.md](NOTICE.md).
