# Attribution

Conclave is a Rust rewrite inspired by and adapting portions of BotArk:
https://github.com/qybaihe/botark at bb0d6f532abedaf8362d4b4e9c1eaf165643b58c.

The original MIT license is included at repository root (Copyright (c) 2026 BotHub contributors).
The initial Rust relay caps are based on `src/renderer/src/rooms/roomRelayCaps.ts`; the incremental event parser is adapted from `src/main/sseParser.ts`. Provider request shape references `src/main/dot/dotClient.ts`, `src/main/dot/dotNormalizers.ts`, `src/main/gemini/geminiClient.ts`, and `src/main/hermes/hermesClient.ts`. No upstream vendor credentials, account records, binaries, logos, or bundled Electron assets are included.

Linux PDF raster preview uses Hayro 0.10.0 (MIT or Apache-2.0), its embedded PDFium/Foxit standard fonts and Adobe CMaps (BSD notices), and seccompiler 0.5.0 (Apache-2.0 or BSD-3-Clause). Their original notices are included in `packaging/linux/licenses/` and the AppImage.

The separate, optional Linux audio helper for AppImage uses the MIT-licensed
PipeWire Rust bindings 0.10.1 and the exact locked dependency notices in
`crates/audio-helper/DEPENDENCY-LICENSES.txt`. It is not linked into the main
Conclave GUI/CLI; distro PipeWire libraries and modules are not bundled.
