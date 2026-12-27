# BotArk migration matrix • baseline bb0d6f5

Statuses: **implemented** = code path exists; **locally verified** = actual local test; **planned** = not implemented. No claim of production parity.

| Area | Status / boundary |
|---|---|
| Rust project, gpui-kit + gpui-fast native shell | Implemented; Linux native binary linked repeatedly, virtual/physical window rendering and live provider acceptance pending |
| Account list, direct conversation, workspace canvas, workbench | Implemented initial UI; Linux native cargo check and build passed at stage 4; runtime/other OS pending |
| Atomic local metadata and transcript persistence | Locally verified atomic persistence; process-exclusive OS lock for GUI/CLI read-modify-write sessions, corrupted workspace fails closed; no encrypted transcript migration yet |
| Per-account network routing | Explicit HTTP(S)/SOCKS5(H) URL, no credentials in config, no ambient proxy or direct fallback; CLI and native UI configuration implemented; actual loopback HTTP proxy fixture verified |
| Credential isolation | Session-only default, explicit Argon2id/XChaCha20-Poly1305 vault; OS keychain migration planned |
| Dot profile discovery, exact room selection, messages POST/history | Priority: Linux native Dot client. Experimental profile roster/detail, explicit profile+room pin, cursor after observed message ID, original RFC3339 timestamps (unknown=0), scoped history merge/dedup/update, CLI list/select/history. No live credential testing. Native GPUI verified profile selection, transactional scoped history and explicit after cursor; outgoing room POST uses exact local message ID and requires matching remote acknowledgement ID (not a reply). Rich media/realtime/goal management next |
| Hermes | OpenAI-compatible chat and native session list/create/select/history, correlated SSE events, explicit once/deny approval and confirmed stop implemented; live Hermes acceptance, jobs and skills planned |
| Gemini API | Text and SSE streaming plus explicit paginated text-generation model discovery/selection implemented; multimodal and usage planned |
| Grok API | API-compatible text and SSE plus native Grok Bot ConnectRPC explicit-token agent roster, selected agent send and transcript subset implemented; no live native compatibility, machine fingerprint emulation, advanced approvals, realtime watcher or multitab agent expansion verified |
| Hark | Explicit session cookie, project list/create/select, async idempotent text send and bounded history snapshot/patch implemented; live provider, project deletion, live browser previews and tools pending |
| Antigravity | Experimental unary JSPB fixed API origin; caller explicit own Cookie, API key and auth-user, existing conversation roster/selection, scoped visible history and async text. No bundled upstream key, login automation, live API acceptance or stream/start cascade yet |
| Gemini Web | Experimental explicit Cookie/bootstrap credential JSON, exact same-origin framed RPC, known conversation list/history/cursor, text follow-up accepted only for a fresh response in selected scope. No login/bootstrap scraping, media, live account or completed reply assertion |
| Meta Muse | Bounded protobuf and authenticated AES-GCM record transport, daemon session/chat allowlist and strict stream/chunk correlation. Offline traffic-key and Snow Noise XX handshake with explicit responder pin and mandatory attestation verifier, CVM challenge denied; WSS and production attestation implementation, UI/live account remain planned. Bounded NDJSON session and explicit parent ID turn observations; provider disabled |
| DS Bot | Native Channel HTTP explicit Cookie, typed bot/room discovery and selection, asynchronous text acceptance, bounded scoped history, GUI and CLI. Real loopback discovery/send/history fixture verified; Relay encryption, MCP, feed, native approvals, memory and media planned |
| Qwen | Official DashScope China/international fixed endpoints; explicit bearer key, text and SSE, offline model presets; regional body/route tests, live account and model activation pending |
| Doubao | Official Ark fixed endpoint, bearer key, text and SSE, offline model presets; nonstream thinking disabled; body/route tests, live account pending |
| Cue | Manus REST v2 explicit API-key profile, actual advertised agent/task pairing, async send acceptance, bounded paginated history and explicit task stop; protocol/endpoint fixtures; live API, native web ConnectRPC/socket, approval and media pending |
| Orca | Explicit local CLI executable path, literal argument vector without shell/PATH discovery, bot/chats discovery, exact chat selection, async accepted receipt and read-only history snapshot. Unix executable fixture verified (literal metacharacters, no shell interpretation); live Orca, remote environments, wait/turn correlation and history merging planned |
| API generation settings | Per-account model, system instruction and temperature for compatible APIs, Gemini API, Qwen/Doubao, exact schedule pins; native session settings excluded; GUI/CLI and deterministic body tests |
| OpenAI-compatible API | Real local HTTP chat integration test passed; model discovery and selection for OpenAI-compatible, Hermes and Grok API implemented, generic list does not establish chat capability |
| Manual rooms and capped auto @relay | Initial implementation; tests cover hop and final conditions; no unbounded relay |
| Workspace file scope | Read-only explicit folder + file selection in workbench, Linux no-follow pinned directory walk, editable composer, separate send; portable non-Linux profile does not claim hostile race resistance |
| MCP Hub, tool approval, local scoped MCP | Loopback Streamable HTTP initialize/session/tools/list/call with explicit one-time call and args preview implemented; stdio launch, remote authenticated MCP, room context and long-lived SSE session recovery planned |
| Shared WebSocket layer | Tungstenite/rustls exact Slack and Muse origin capability, bounded frames, direct explicit proxy refusal, local TCP upgrade fixture; live WSS acceptance pending |
| Slack Socket Mode | Explicit app/bot tokens, fixed auth.test/apps.connections.open and validated WSS, exact workspace identity and channel/thread binding, durable local inbox and dedup, explicit reviewed thread reply. Native UI worker and explicit review/send, persistence before ACK, actual reopen/dedup fixture and unchanged reply guard; real account acceptance pending; no automatic agent dispatch |
| Room goals/task strip, artifact gallery | Basic status and finals; Copy Markdown and create-new file exports; rich artifact lens pending |
| Outbox states, no auto retry on ambiguous POST | Core locally verified |
| SSE parser | Locally verified incremental parser; native live preview and bounded provider stream path implemented; hosted/native GUI verification pending |
| Login browsers, token/JSON migration, isolated persistent credentials | Planned; session mask only |
| Named local API chats | OpenAI-compatible, Gemini API, Grok API, Qwen/Doubao: independent named transcripts and original default chat, GUI/CLI create/select, exact account/session schedule pin, no remote session creation; native Hermes routes remain separate. |
| Transcript search | Native local search across account, room and archived sessions; bounded results, Unicode snippets, exact-message read-only preview and CLI. Core search tests verified |
| Command palette | Native filterable navigation to accounts, rooms and workspace panels; Ctrl/Cmd+Shift+P and search shortcut. Runtime acceptance pending |
| Native media, rich canvas, PDF and markdown | Initial bounded PNG/JPEG local decode and metadata-stripped PNG preparation, SHA-256 confirmation and explicit OpenAI-compatible/Gemini image body builders; CLI preview and exact-digest explicit send implemented, image metadata only in transcript, no automatic re-upload. Native image preview, PDF and rich canvas pending |
| Schedules | Native one-time/interval direct-account prompts while app runs, exact target pin, atomic claim and run history, missed/blocked skip, pause/resume recurring. CLI add/pause/resume/scoped tick and explicit Run now; real loopback HTTP test verifies durable once-only claim and reply. Daily/weekly/cron, rooms and background service planned |
| Mobile sync, encrypted bundles, peer sync | Planned |
| Native MSI/DMG/Windows package and Linux distribution | Planned; CI configured |
| Full OS-native app behavior on macOS / Windows / Linux | Runtime acceptance pending |
