# Conclave

Rust desktop client for ChatGPT Dot, built with GPUI Kit and GPUI Fast.

- Direct and group chats, with one active conversation owner per account.
- Markdown, search, attachments, transcript export and local schedules.
- Native App-Server mode, workspace tools and optional encrypted credentials.

Linux is the primary target. Other provider adapters are experimental.

## Build

On Debian or Ubuntu, install the native dependencies and use the pinned Rust toolchain:

```sh
sudo apt-get install build-essential binutils pkg-config fontconfig libfontconfig-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev libudev-dev libgl-dev libegl-dev libvulkan1
cargo build --locked --release
cargo run --locked
```

CLI and tests:

```sh
cargo run --locked --no-default-features --bin conclavectl -- status
cargo test --locked --no-default-features
```

AppImage and experimental Bundle builds: [Linux packaging](packaging/linux/README.md).

## Local data

- Use an absolute `CONCLAVE_DATA_PATH` to select the same workspace from the GUI and CLI. Use separate directories for independent installations; workspaces in one directory share `credentials.vault`.
- Credentials remain in the session unless explicitly saved to the encrypted vault.
- Close Conclave and conclavectl, then back up the workspace directory (including its vault) before switching versions. Downgrades may require restoring an older compatible backup.
- Review remote actions before sending; uncertain delivery is not retried automatically.

The Dot integration is experimental and tested with synthetic accounts. Conclave is not an official OpenAI application.

## License

[MIT](LICENSE). See [NOTICE.md](NOTICE.md) for [BotArk](https://github.com/qybaihe/botark) attribution and third-party licenses.
