# Native transcript Markdown (Dot / Linux)

This is a scoped native equivalent of BotArk's `chat/MarkdownText.tsx`, not a webview. Committed assistant messages use the existing dependency `markdown` 1.0.0's GFM syntax tree and GPUI's native styled text and layout. User and system messages remain literal; streaming stays plain until a message is committed.

Implemented: headings, paragraphs, bold/emphasis/strikethrough, inline monospace code, fenced code blocks with language, blockquotes, rules, ordered/bulleted/task lists, and GFM tables with native layout. Text styling handles UTF-8 byte ranges, including mixed scripts and nested emphasis. Links (including link destination), image notation, raw HTML, unsupported syntax are shown as literal source. No external asset loading, clickable URL, script execution, HTML rendering, automatic link navigation, remote media request, document access, or widget callback is provided. Math, syntax highlighting, link confirmation UI, rich remote media and interactive widgets remain separate tasks.

Safety/performance: 32 KiB, 512 lines, 512 delimiter characters per parsed message; at most 512 AST nodes, depth 12, 12 table columns. At most 64 most recent assistant messages and 256 KiB of their total rich source in any frame; earlier messages remain exact plain text. Above bounds, use exact plain text, not a partially parsed tree. Underlying messages, persistence, export and transport are unchanged. No actual account or remote server is required to exercise any of this.

Fixture: Linux desktop-smoke with synthetic Markdown assistant text including table, checklist, code, inert external link and inert image notation. No live credential.
