# DotPool

DotPool is a Rust-native rewrite of [BotArk](https://github.com/qybaihe/botark) for a unified desktop agent workspace. It uses **GPUI Kit 1.1.0 / GPUI Fast 0.1.24**, not Electron or a browser wrapper. Baseline upstream: `bb0d6f532abedaf8362d4b4e9c1eaf165643b58c` (MIT).

This repository is under active migration. Commits may precede CI; see [migration matrix](docs/PARITY.md) for implemented, unverified and planned capabilities.

## First vertical slice

- Multi-account roster, local conversations, agent workbench and workspace dashboard.
- Explicit API credentials held in memory, with an optional password-encrypted local vault (never in workspace JSON).
- HTTP adapters: ChatGPT Dot (experimental native room API), Hermes native sessions and approval-gated streaming (plus API-compatible chat), Gemini API, Grok API, Hark native project/text delivery, OpenAI-compatible API, official-region Qwen and Doubao Ark APIs. Native Grok Bot ConnectRPC agent list / selected agent text delivery / transcript subset is implemented experimentally; DS Bot direct Channel uses explicitly supplied session Cookie, typed bot/room selection, text acceptance and history; other remaining proprietary adapters are not yet ported.
- Manual and bounded autonomous collaboration rooms with exact @aliases, hop/revisit/turn limits, local stop, and final deliverables.
- Atomic local snapshot, delivery states, no ambiguous-write retries, bounded HTTP result and incremental SSE streaming for direct Gemini / Hermes / Grok API / OpenAI-compatible chats.
- Local prompt schedules with exact account/route pins, durable claim before dispatch, missed-slot skips, and bounded run history. GUI runs only while open; explicit scoped CLI tick supports headless integration.
- Per-account explicit HTTP(S)/SOCKS5(H) network routes (credential-free, no direct fallback), local transcript search across current and archived sessions, and native navigation palette.
- Approval-gated local folder context in the workbench (text read into the editable composer, never auto-sent) and Markdown transcript export and native MCP Workspace with loopback Streamable HTTP server registration, read-only tool discovery, exact preview and explicit one-time tool execution.

## Build

Rust 1.100.1, C toolchain and platform GUI SDKs. On Linux (Debian/Ubuntu):

```sh
sudo apt-get install build-essential pkg-config libfontconfig1-dev libfreetype6-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libudev-dev libgl1-mesa-dev
cargo run --locked --bin dotpool
```

On macOS install Xcode Command Line Tools; on Windows use the MSVC Rust toolchain and Visual Studio C++ Build Tools. Native platform runtime and live account acceptance are pending.

Headless core:

```sh
cargo test --locked --no-default-features
cargo run --locked --no-default-features --bin dotpoolctl -- providers
```

## Privacy and acceptance

Account metadata and transcripts are local plaintext JSON in the user's application-data directory; secret strings are session-only unless explicitly saved into the Argon2id/XChaCha20-Poly1305 vault. OS keychain migration is not yet implemented. No telemetry. The native providers have separate exact origin or explicit HTTPS/loopback endpoint validation. No auto-login, session-cookie capture, proxy rotation, or automated CAPTCHA. No live production account was tested. Upstream product features not listed as implemented are not silently simulated.

The MIT notice from BotArk is preserved in [LICENSE](LICENSE). See [attribution](docs/ATTRIBUTION.md).

### Named local API chats

For stateless compatible text APIs, use the account panel to create/select an empty named chat or return to the default conversation. CLI: `dotpoolctl chats ACCOUNT`, `dotpoolctl chat-new ACCOUNT TITLE`, `dotpoolctl chat-select ACCOUNT default|SESSION_UUID`. Switching preserves complete transcripts and does not contact providers. Existing schedules only dispatch when the exact original account and session are active.

### Linux / Dot priority

The primary target is now the native ChatGPT Dot client on Linux. Other providers remain available as experimental modules; Slack and Windows/macOS parity are deferred. For explicit authorized Dot credentials, `dotpoolctl dots ACCOUNT` lists profiles; `dotpoolctl dot-select ACCOUNT PROFILE` re-reads exact profile details before binding the room. `dotpoolctl dot-history ACCOUNT [AFTER_MESSAGE_ID]` uses the selected room and persists scoped observations; `has_more` is reported without assuming a pagination direction. No automatic profile creation or credential acquisition.

CI on push/PR now checks Linux core and desktop only. macOS/Windows are still available through manual workflow dispatch with `include_deferred_platforms`; no OS support is claimed without native acceptance.

Dot image dispatch uses the selected room’s native multipart file registration, then a single JSON message POST with the resulting file ID. The approved normalized PNG digest must match; original path and metadata are never uploaded. A failed or cancelled operation is not retried, and a registered file may remain if the message was not sent. Live account validation is pending.


Dot optional ChatGPT workspace ID can be set before selecting a profile (GUI or `dotpoolctl dot-workspace ACCOUNT WORKSPACE`). A selected profile/room cannot be reassigned to another workspace; create a separate local account. For an observed room file, choose an explicit new path in the Dot inspector or use `dotpoolctl dot-download ACCOUNT REMOTE_MESSAGE_ID FILE_ID NEW_PATH`. Only file IDs observed in the selected transcript are accepted. Fixed `/files/download/{id}` metadata resolution, narrow HTTPS file host allowlist, no redirects or bearer on storage, 16 MiB maximum, no overwriting or automatic opening. URLs and raw bytes are not stored in the transcript.

Linux offscreen renderer smoke (synthetic profile/room only, no outbound actions): cargo test --locked --features desktop-smoke --bin dotpool native_dot_offscreen_window -- --nocapture. Optional DOTPOOL_SMOKE_SCREENSHOT names a PNG output for inspection. A real WGPU renderer is required; no fake renderer fallback.

### Linux packaging: AppImage only

Use packaging/linux/build_appimage.py with explicit DotPool binaries, intended architecture, verified AppImage tool/runtime and SHA-256 values. The builder does not fetch tools or install system packages; it audits ELF architecture and dependencies and produces a new non-overwriting image. Stage65 local x86_64 Type 2 image build, extract and isolated CLI status passed; target distro dependencies and GLIBC compatibility remain explicit. No DEB, RPM, or ZIP distribution.
