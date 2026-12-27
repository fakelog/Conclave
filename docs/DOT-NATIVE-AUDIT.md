# Dot native App-Server parity audit (BotArk → DotPool stage 66)

Scope: Dot only, native Linux/GPUI-fast. Excludes Slack, Windows/macOS and unrelated providers. Reviewed local BotArk sources `upstream/src/main/dot/dotClient.ts`, `dotAuth.ts`, `dotNormalizers.ts`, `dotIpc.ts`, `dotClient.test.ts`, `upstream/src/adapters/dot/DotAdapter.ts`, `upstream/docs/dot/protocol.md` against immutable DotPool stage66 (main 3588cbb… per integration baseline). This is source/fixture evidence, not a network capture; no real account exercised. Upstream itself uses private service protocols; server availability and present behavior are unverified.

## Two separate products behind one account

- **Calpico Room / Celsius (default BotArk `mode: dot`)**: an actual Dot profile's messaging-room timeline; asynchronous accepted HTTP POST to `/messaging/rooms/{roomId}/messages`, subsequent room messages and activity via Celsius and polling, potentially multiple assistant bubbles, background root processing, attachments, profile/runtime/room operations. Calpico message and room identifiers are not native turn/thread identifiers. Existing DotPool stage66 implements this route/subset; its `dot.rs` calls it “native profile / history” meaning actual service, not App-Server native model turns.
- **Native (`mode: native`)**: separate interactive Codex Cloud App-Server session on fixed WebSocket. Explicit native model/effort selection, client starts or resumes a thread and streams a turn's agent-message deltas/tool observations to the local conversation. No implicit Calpico send, no native attachments in upstream's `turn/start` implementation, no room acknowledgement, no equivalent full room history. A native local conversation persists the returned remote thread ID for subsequent sends. No live server behavior inferred from names or docs.
- Profile's `activeRootThreadId` used by stage66's goal flow is not automatically a native chat thread. Never substitute the room or profile's active root thread as a native conversation ID; the upstream IPC overloads `roomId` with a native thread ID only if distinct from stored Calpico room, but Rust should represent these as distinct types.
- Upstream `cancelDotTurn` has two paths: native current turn's interrupt callback, vs Calpico targeted runtime pause/wait 600 ms/resume (separate profile-wide action). **Never substitute the profile-wide operation for a native interrupt.**

## Exact source payload inventory

Upstream `withAppServerWs` (dotClient.ts ~1518–1641) uses fixed `wss://codex-cloud-backend.chatgpt.com/`; subprotocols `codex-app-server`, `codex-client.browser`, `openai-bearer.<explicit access token>`; origin chatgpt.com, Chrome UA, resolved proxy. DotPool stage66 `websocket.rs::Endpoint::dot_app_server` already has fixed URL/origin/protocols with sanitized credential and loopback test variant; `dot_goal.rs::Rpc` currently sequential and request/response only, ignores notifications, has bounded observation/deadline. It initializes with DotPool name/version rather than pretending to be browser. Explicit proxy and workspace routes are currently rejected by App-Server adapter; source only establishes proxy via upstream agent, no workspace-specific WS route.

Every call envelope is `{"jsonrpc":"2.0","id":<positive integer>,"method":...,"params":...}`; response has matching id and result or error. Notification has no id. Source-observed request parameters:

| Method | Exact parameters / behavior | stage66 |
|---|---|---|
| initialize | `{"clientInfo":{"name":"chatgpt-web","title":"ChatGPT Dot","version":"1.0.0"},"capabilities":{"experimentalApi":true}}` | Implemented with honest DotPool client identity |
| initialized | Unnumbered notification without params | Implemented |
| account/rateLimits/read | `{}` | Typed CLI observation, loopback tests; stage67 adds explicit GUI readout; native-mode selection remains absent |
| model/list | `{"includeHidden":true,"cursor":null,"limit":100}` | Typed first page, CLI + fixture; stage67 shows roster; no native mode/model/effort controls |
| thread/goal/get | `{"threadId":threadId}` | Implemented for freshly verified exact profile/room/root; not native chat goal |
| thread/goal/set | `{"threadId":threadId,"goal":goal}` | Implemented, reviewed prior/readback (not atomic CAS) |
| thread/goal/clear | `{"threadId":threadId}` | Implemented, reviewed prior/readback |
| thread/resume | `{"threadId":requestedThreadId,"model":model,"serviceTier":"fast","approvalPolicy":"never"}` | Missing. Upstream uses for existing native conversation; falls back to thread/read then thread/start on failure. Safer Rust should stop on mismatch/uncertain resume rather than silently start another thread. |
| thread/read | `{"threadId":requestedThreadId}` | Missing via App-Server; upstream uses for native resume fallback and Calpico root busy observation. Read response includes `thread.id`, optionally `thread.status.type`. |
| thread/start | `{"model":model,"serviceTier":"fast","approvalPolicy":"never"}` | Missing. Source falls back to fabricated random UUID if server omitted ID; Rust must require observed server ID and reject absent/changed ID. |
| turn/start | `{"threadId":threadId,"input":[{"type":"text","text":text}],"model":model,"effort":effort,"serviceTier":"fast"}` | Missing. Defaults upstream model `gpt-6-astra`, effort `medium`. Explicit text only, no arbitrary RPC or extra attachment payload. |
| turn/interrupt | `{"threadId":threadId,"turnId":remoteTurnId}`; upstream fixed id 999 on active open socket; then abort/close local | Missing. On stop require known observed remote turn ID; report request sent vs confirmed vs unknown. No remote interrupt if start acceptance is unknown. |
| GET /backend-api/tbo/{dotId}/threads | No extra query in source; profile-scoped HTTP thread roster | Implemented via dot.rs `dot_threads` and Goals panel/CLI; **not** App-Server native thread list. |

There is **no** native `thread/list`, `turn/resume`, native history download, or arbitrary native thread import/list call in BotArk scanned sources/docs. `dotIpc.ts::listThreads` delegates to REST roster above. In native mode `listRoomMessages` with no explicit Dot/room returns empty list. Do not invent JSON-RPC methods, pagination fields or attachment shapes. Persist local native thread references from observed start/resume; show local roster by account/conversation only.

`approvalPolicy:"never"` is the exact upstream field (no interactive approvals), not an assertion about remote sandboxing. Native App-Server may invoke server-side tools autonomously. Keep the route explicitly selected, disclose that tool behavior is server-side, do not issue local tool executions, accept tool approval requests, configure sandbox restrictions not observed in source, or bypass policy. If required safe server-side controls are not evidenced, keep actual remote actions unavailable rather than silently assuming them. Fixture-only verification is the current user constraint.

## Notifications / tools

`streamDotNativeTurn` (dotClient.ts ~1722–1944) uses distinct remote turn ID vs local client turn. Exact representative source forms (not claimed network captures):

- `{"jsonrpc":"2.0","method":"turn/started","params":{"threadId":"t","turn":{"id":"u"}}}`: marks acknowledged; turn/start response also contains `result.turn.id`. Sent notification emitted only once even if both arrive.
- `item/started`: `params.item` contains `id,type`; agentMessage changes current message ID (`dot_<itemId>`); userMessage and reasoning ignored. All other item types treated as tool *observations*.
- `item/agentMessage/delta`: `params.delta` string appended, callback cumulative text. Upstream filters `params.threadId` (when present) and `params.turnId` or `params.turn.id` after turn ID observed. Rust must guard scope/ambiguity, with bounded early notification queue to handle events before RPC response, and never trust foreign/missing identifiers for terminal success.
- `item/completed`: agentMessage final `item.text` replaces cumulative text if non-empty and at least as long (upstream heuristic); known tool ID updated completed. Multiple assistant item handling should be per-item to avoid conflating text. Do not assume tool success from “completed” if result schema unknown.
- `turn/completed` with `params.turn.status`: completed is terminal; failed or non-null error is terminal failure; interrupted/cancelled/canceled is 499; upstream categorizes rate/usage/quota/insufficient error info or 429-like message as 429 and other failure as 502. `turn/failed` terminal; `error` terminal only when `willRetry:false` or `will_retry:false`; retry notifications must not trigger a new start. Upstream unit fixtures specifically test failure, cancellation, rate limits, and non-retried error without fake final success.
- `normalizeDotNativeTool` (dotNormalizers.ts 351–362) returns id, name from tool → command → item type; status running; optional summary only when command string. On completion upstream simply marks the known tool id completed, not local execution or arbitrary function dispatch. Reasoning excluded. Native callback has optional richWidgets but this method never populates them; no new widget protocol inferred.
- Source bounds: scoped socket timeout 35 s normal, 120 s native turn; active turn map per account cancels previous, profile switch/credential revision invalidate, cleanup removes listeners/closes socket. Upstream accepts events omitting thread/turn IDs, uses random IDs for missing items, and swallows malformed frames; these are not requirements to replicate unsafe behavior.

## Stage66 gap matrix and staged plan

| Capability | Status against BotArk native source | Next change |
|---|---|---|
| Explicit access token; fixed known endpoint, origin/subprotocol | Partial reuse; no auto-refresh; proxy/workspace fail closed | Reuse credential + endpoint with safe isolation; source review proxy transport only; no browser login/token harvesting. |
| RPC initialize / goal / quotas / model catalog | Local fixture-tested subset | Separate reusable bounded RPC transport from goal-only logic without regressing exact goal prior/readback. Keep goal/profile routing separate. |
| Room/native account mode | Missing | Add default Calpico enum, backward-compatible serde; typed Native conversation target, no room-ID reuse. Explicit native mode and model/effort UI + CLI, confirmation before changing target; no background/schedule auto-native migration. |
| Fresh native thread and exact resume/read | Missing | Add bounded one-shot fixture transport using payloads above; validate exact server IDs. Distinct local thread references per account/conversation; reject mismatched/uncertain resume, no implicit new thread. |
| Native turn notifications / send | Missing | Single-state-machine stream, per-turn pending response/notification correlation; bounded text, ID, tool count, messages and deadline; accepted != reply/completed. Reject foreign/ambiguous terminal. Never duplicate POST or turn/start. |
| Native tool progress | Missing | Observation-only typed render cards, id/status/text summaries; no reasoning, commands executed, external content actions, credentials in logs, or speculative event types. |
| Native stop | Local stop only for Dot in GUI; Hermes separate | Native transport owns interrupt, known ID only, one request, exact ack/terminal, uncertainty visible. Local cancellation before ID does not claim remote stop. |
| Native history/roster | Upstream has local session reference, not network native list | Native local timeline persistence and roster after explicit observed ID; no guessed RPC. Keep Calpico REST profile roster separate. |
| Native attachment, rich widgets, cross-account thread state | Not in native method | Explicit unsupported; do not use Calpico paths or auto-migrate; upstream's Calpico attachments are separate. |
| Rate-limit/model display | CLI only, local fixture | GPUI panel for observed catalog and quotas, account scope, missing values distinct from zero, roster model selection only explicitly chosen. |
| Real account compatibility | Not tested | No real connection tests per user. All acceptance via synthetic loopback scenarios. |

Suggested implementation sequence (feature subagents own separate files; architect integrates):

1. **Types/router/persistence**: independent account mode + native local conversation state, migrate old snapshot with Calpico default, reject non-Dot/native mode confusion, freeze target while active, invalidate state on selector/credential/profile changes; no native schedules at first.
2. **Transport/stream**: reusable typed RPC scope; exact initialize/start/resume/read/turn/start; interleaving synthetic loopback server; no speculative routes; fixture captures exact payloads and checks no extra messages.
3. **Stream state + cancel**: duplicate/out-of-order started/response, foreign thread/turn, early event buffer, multi-agent message items, tools observation, interrupted/failed/rate-limit/non-retried terminal, timeout/cancel-before-ID/cancel-after-ID and ack uncertainty; no tool execution or automatic retry.
4. **CLI and GPUI** independently integrate explicit new/select/resume native local chat, current model+effort, draft/plain-text unsupported image disclosure, activity/tool progress, cancel result, separate native vs Calpico timeline. Persist accepted native ID only when correlated; don't save invented remote IDs. Fixture UI and offline render smoke.
5. **Audit/verification**: run Rust unit + loopback HTTP/WS tests, backward snapshot load, CLI argument routing; check malformed/missing/wrong ids and untrusted method requests are guarded. Linux AppImage only; CLI empty state and extraction smoke, no release or login test.

Do not report the native stream feature complete until actual source-derived state machine and CLI/GUI wiring have passed fixture tests. Even then report “offline verified”, not service acceptance. Source parity is not production compatibility.
