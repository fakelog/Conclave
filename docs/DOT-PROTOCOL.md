# Dot protocol provenance

Pinned MIT BotArk source: https://github.com/qybaihe/botark/tree/bb0d6f532abedaf8362d4b4e9c1eaf165643b58c (LICENSE and attribution retained).

This is a Rust port, not a replacement API. All provider methods below follow named upstream protocol paths; Rust storage, GPUI and conservative validation are new implementation code. Production network access is not tested here, by user direction. Tests use isolated synthetic/loopback accounts and an offscreen native renderer.

| DotPool implementation | Upstream source anchor | Scope |
|---|---|---|
| src/dot.rs profile list/detail | src/main/dot/dotClient.ts listDots, getDot; dotNormalizers.ts normalizeDotProfile | GET /tbo and GET /tbo/{id}, exact profile/room |
| Room history/send | dotClient.ts fetchRoomHistory, sendRoomMessage; dotNormalizers.ts normalizeRoomMessage | GET/POST /messaging/rooms/{id}/messages, explicit after cursor and matching acknowledgment |
| Image upload | dotClient.ts registerDotRoomAttachment | POST multipart /messaging/rooms/{id}/files, then referenced file ID in one message POST |
| Live observations | dotClient.ts triggerRoomLivePush; dotNormalizers.ts normalizeCalpicoRoomEvent | POST /messaging/rooms/{id}/live; bounded SSE, no implicit reconnect |
| File download | dotClient.ts downloadDotFile; dotAuth.ts dotFileHeaders | fixed /files/download/{id}, narrower HTTPS allowlist, no credential forwarding to storage |
| Profile runtime | dotClient.ts pauseDotRuntime, resumeDotRuntime | explicit runtime pause/resume, fresh read-back, no automatic interrupt cycle |
| Thread roster | dotClient.ts listDotThreads | GET /tbo/{id}/threads, no fabricated ID |
| src/dot_goal.rs | dotClient.ts withAppServerWs, getDotThreadGoal, setDotThreadGoal, clearDotThreadGoal; dotAuth.ts dotAppServerProtocols | fixed app-server WS and exact root thread; read/review/write/read-back, direct only |
| Account library/page create | dotClient.ts listDotLibraryNodes, createDotPage; DotInfoSections.tsx | GET /files/library/nodes and POST /pages, account scope, local review |
| Usage and models | dotClient.ts getDotRateLimits, listDotModels | exact read-only account/rateLimits/read and model/list RPC; first page, no entitlement claim, GPUI+CLI |
| Local schedules | DotPool src/schedule.rs | Rust-native local automation; **not** a claim of remote Dot tasks API |

Unverified or absent protocol features remain explicitly deferred. No browser credential retrieval, CAPTCHA bypass, bundled secrets, automatic live tests, or attempts to access real accounts. Images and files in test fixtures are synthetic.
