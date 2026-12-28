//! Untrusted remote Markdown rendered exclusively as native GPUI text and shapes.
//! Never converts Markdown into HTML, invokes a browser, dereferences links,
//! fetches images or executes snippets. Limits affect only the rich view; the
//! exact original transcript remains available in the model and export.
use gpui_kit::{
    Div, FontStyle, FontWeight, HighlightStyle, Hsla, ParentElement, SharedString,
    StrikethroughStyle, Styled, StyledText,
    base::ColorTokens,
    component::{button::Button, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px,
};
use markdown::{ParseOptions, mdast::Node};
use std::ops::Range;

const MAX_BYTES: usize = 32 * 1024;
const MAX_LINES: usize = 512;
const MAX_MARKERS: usize = 512;
const MAX_NODES: usize = 512;
const MAX_DEPTH: usize = 12;
const MAX_COLUMNS: usize = 12;
const MAX_RICH_MESSAGES: usize = 64;
const MAX_RICH_BYTES_PER_FRAME: usize = 256 * 1024;

/// Shared aggregate cap for transcript rich rendering. Newest-first callers
/// stop at the first non-admitted item; older text remains literal.
#[derive(Default)]
pub(super) struct RichBudget {
    count: usize,
    bytes: usize,
}
impl RichBudget {
    pub(super) fn admit(&mut self, source_bytes: usize) -> bool {
        let next = self.bytes.saturating_add(source_bytes);
        if self.count >= MAX_RICH_MESSAGES || next > MAX_RICH_BYTES_PER_FRAME {
            return false;
        }
        self.count += 1;
        self.bytes = next;
        true
    }
}

/// Only the bounded recent tail is rich-rendered. All older messages retain
/// original plain text until transcript virtualization is implemented.
pub(super) fn rich_start(messages: &[conclave::Message]) -> usize {
    let mut budget = RichBudget::default();
    for (i, m) in messages.iter().enumerate().rev() {
        if m.role == conclave::Role::Assistant && !budget.admit(m.text.len()) {
            return i + 1;
        }
    }
    0
}

fn parse(source: &str) -> Option<Node> {
    // Bound lexical input before parser invocation, including delimiter runs
    // and potential nested list/quote/inline constructs. The renderer does
    // an independent iterative shape check before recursive lowering.
    if source.len() > MAX_BYTES
        || source.lines().take(MAX_LINES + 1).count() > MAX_LINES
        || source
            .bytes()
            .filter(|b| b"*_`~#>[](|!+-.".contains(b))
            .take(MAX_MARKERS + 1)
            .count()
            > MAX_MARKERS
    {
        return None;
    }
    let tree = markdown::to_mdast(source, &ParseOptions::gfm()).ok()?;
    let mut stack = vec![(&tree, 0)];
    let mut nodes = 0;
    while let Some((node, depth)) = stack.pop() {
        nodes += 1;
        if nodes > MAX_NODES || depth > MAX_DEPTH {
            return None;
        }
        if let Node::Table(table) = node
            && (table.align.len() > MAX_COLUMNS
                || table
                    .children
                    .iter()
                    .any(|r| r.children().is_some_and(|c| c.len() > MAX_COLUMNS)))
        {
            return None;
        }
        if let Some(children) = node.children() {
            stack.extend(children.iter().map(|child| (child, depth + 1)));
        }
    }
    Some(tree)
}

#[derive(Clone, Copy)]
struct MarkdownColors {
    foreground: Hsla,
    muted: Hsla,
    panel: Hsla,
    border: Hsla,
}
impl MarkdownColors {
    // The caller supplies the actual foreground of the surrounding surface,
    // not an inferred light/dark palette. All other roles are stock tokens.
    fn new(colors: ColorTokens, foreground: Hsla) -> Self {
        Self {
            foreground,
            muted: colors.muted_foreground,
            panel: colors.muted,
            border: colors.border,
        }
    }
}

// Render unsupported markup and destinations as verbatim native text. Keeping
// the source spelling prevents a deceptive label from obscuring its URL.
fn literal<'a>(node: &Node, source: &'a str) -> &'a str {
    node.position()
        .and_then(|p| source.get(p.start.offset..p.end.offset))
        .unwrap_or("[unsupported Markdown]")
}

#[derive(Default)]
struct Inline {
    text: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    mono: Vec<(Range<usize>, SharedString)>,
}
impl Inline {
    fn push(&mut self, text: &str, style: HighlightStyle, code: bool) {
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        if start < end {
            if style != HighlightStyle::default() {
                self.styles.push((start..end, style));
            }
            if code {
                self.mono.push((start..end, "monospace".into()));
            }
        }
    }
    fn lower(&mut self, nodes: &[Node], style: HighlightStyle, source: &str, p: MarkdownColors) {
        for node in nodes {
            match node {
                Node::Text(text) => self.push(&text.value, style, false),
                Node::Break(_) => self.push("\n", style, false),
                Node::Strong(n) => self.lower(
                    &n.children,
                    HighlightStyle {
                        font_weight: Some(FontWeight::BOLD),
                        ..style
                    },
                    source,
                    p,
                ),
                Node::Emphasis(n) => self.lower(
                    &n.children,
                    HighlightStyle {
                        font_style: Some(FontStyle::Italic),
                        ..style
                    },
                    source,
                    p,
                ),
                Node::Delete(n) => self.lower(
                    &n.children,
                    HighlightStyle {
                        strikethrough: Some(StrikethroughStyle {
                            thickness: px(1.),
                            color: None,
                        }),
                        ..style
                    },
                    source,
                    p,
                ),
                Node::InlineCode(n) => self.push(
                    &n.value,
                    HighlightStyle {
                        background_color: Some(p.panel),
                        ..style
                    },
                    true,
                ),
                // Link, image, raw HTML, math, and arbitrary unsupported nodes:
                // source-only, no interactive elements nor remote references.
                _ => self.push(literal(node, source), style, false),
            }
        }
    }
}

fn inline(nodes: &[Node], source: &str, p: MarkdownColors) -> StyledText {
    let mut out = Inline::default();
    out.lower(nodes, HighlightStyle::default(), source, p);
    StyledText::new(out.text)
        .with_highlights(out.styles)
        .with_font_family_overrides(out.mono)
}

type DirectCodeAction<'a> = (
    &'a super::direct_copy::CopyRowAction,
    &'a super::direct_copy::DirectCopyPin,
);

fn fenced_range(node: &Node, source: &str) -> Option<Range<usize>> {
    let Node::Code(code) = node else { return None };
    let position = node.position()?;
    let range = position.start.offset..position.end.offset;
    // Only the existing parsed backtick-fence cards get a copy command.
    (!code.value.is_empty() && source.get(range.clone())?.starts_with("```")).then_some(range)
}

pub(super) fn resolve_fenced_code(source: &str, expected: Range<usize>) -> Option<String> {
    let tree = parse(source)?;
    let mut stack = vec![&tree];
    while let Some(node) = stack.pop() {
        if let Node::Code(code) = node
            && fenced_range(node, source) == Some(expected.clone())
        {
            return Some(code.value.clone());
        }
        if let Some(children) = node.children() {
            stack.extend(children);
        }
    }
    None
}

type CodeButton<'a> = &'a dyn Fn(Range<usize>) -> Button;

fn block(node: &Node, source: &str, p: MarkdownColors, action: Option<CodeButton<'_>>) -> Div {
    let base = div().w_full().min_w_0().text_color(p.foreground);
    match node {
        Node::Root(n) => base.child(
            v_flex()
                .gap_2()
                .children(n.children.iter().map(|c| block(c, source, p, action))),
        ),
        Node::Paragraph(n) => base.text_sm().child(inline(&n.children, source, p)),
        Node::Heading(n) => base
            .font_weight(FontWeight::BOLD)
            .text_size(px(match n.depth {
                1 => 22.,
                2 => 19.,
                3 => 17.,
                _ => 15.,
            }))
            .child(inline(&n.children, source, p)),
        Node::Blockquote(n) => base.border_l_2().border_color(p.border).pl_3().child(
            v_flex()
                .gap_1()
                .children(n.children.iter().map(|c| block(c, source, p, action))),
        ),
        Node::ThematicBreak(_) => base.h(px(1.)).bg(p.border),
        Node::Code(n) => base
            .rounded_md()
            .bg(p.panel)
            .border_1()
            .border_color(p.border)
            .p_3()
            .child(
                v_flex()
                    .gap_1()
                    .when_some(
                        action.zip(fenced_range(node, source)),
                        |el, (action, range)| {
                            el.child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(p.muted)
                                            .child(n.lang.clone().unwrap_or_else(|| "code".into())),
                                    )
                                    .child(action(range)),
                            )
                        },
                    )
                    .when(
                        action.is_none() || fenced_range(node, source).is_none(),
                        |el| {
                            el.when_some(n.lang.as_ref(), |el, lang| {
                                el.child(div().text_xs().text_color(p.muted).child(lang.clone()))
                            })
                        },
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family("monospace")
                            .child(n.value.clone()),
                    ),
            ),
        Node::List(n) => base.child(v_flex().gap_1().children(n.children.iter().enumerate().map(
            |(i, item)| {
                let prefix = if let Node::ListItem(item) = item
                    && let Some(checked) = item.checked
                {
                    if checked {
                        "☑".to_owned()
                    } else {
                        "☐".to_owned()
                    }
                } else if n.ordered {
                    format!("{}.", n.start.unwrap_or(1).saturating_add(i as u32))
                } else {
                    "•".to_owned()
                };
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .flex_shrink_0()
                            .text_color(p.muted)
                            .child(prefix),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(block(item, source, p, action)),
                    )
            },
        ))),
        Node::ListItem(n) => base.child(
            v_flex()
                .gap_1()
                .children(n.children.iter().map(|c| block(c, source, p, action))),
        ),
        Node::Table(n) => {
            base.border_1()
                .border_color(p.border)
                .rounded_md()
                .child(
                    v_flex().children(n.children.iter().enumerate().map(|(i, row)| {
                        if let Node::TableRow(row) = row {
                            h_flex()
                                .items_start()
                                .when(i == 0, |el| el.bg(p.panel).font_weight(FontWeight::BOLD))
                                .children(row.children.iter().map(|cell| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .p_2()
                                        .border_b_1()
                                        .border_color(p.border)
                                        .text_sm()
                                        .child(if let Node::TableCell(c) = cell {
                                            inline(&c.children, source, p)
                                        } else {
                                            StyledText::new(literal(cell, source).to_owned())
                                        })
                                }))
                        } else {
                            h_flex().child(literal(row, source).to_owned())
                        }
                    })),
                )
        }
        _ => base.text_sm().child(literal(node, source).to_owned()),
    }
}

pub(super) fn render(source: &str, colors: ColorTokens, foreground: Hsla) -> Div {
    render_direct(source, colors, foreground, None)
}

/// Native completed items use the same bounded parser with no action
/// builder. Return None for an unrenderable item so its exact literal body
/// remains unchanged; URLs/images/HTML are inert source, never resources.
pub(super) fn render_passive_if_parsed(
    source: &str,
    colors: ColorTokens,
    foreground: Hsla,
) -> Option<Div> {
    let tree = parse(source)?;
    Some(block(
        &tree,
        source,
        MarkdownColors::new(colors, foreground),
        None,
    ))
}

/// Passive group Markdown upgrades only genuine supported structure. A plain
/// paragraph or unsupported-only markup keeps the exact literal presentation.
fn has_group_structure(tree: &Node) -> bool {
    let mut nodes = vec![tree];
    while let Some(node) = nodes.pop() {
        if matches!(
            node,
            Node::Heading(_)
                | Node::List(_)
                | Node::Blockquote(_)
                | Node::ThematicBreak(_)
                | Node::Table(_)
                | Node::Strong(_)
                | Node::Emphasis(_)
                | Node::Delete(_)
                | Node::InlineCode(_)
                | Node::Break(_)
        ) {
            return true;
        }
        // The passive inline renderer keeps unsupported nodes as source,
        // including their nested children. Do not search inside those nodes.
        if matches!(node, Node::Root(_) | Node::Paragraph(_))
            && let Some(children) = node.children()
        {
            nodes.extend(children);
        }
    }
    false
}

pub(super) fn render_group_passive_if_structured(
    source: &str,
    colors: ColorTokens,
    foreground: Hsla,
) -> Option<Div> {
    let tree = parse(source)?;
    if !has_group_structure(&tree) {
        return None;
    }
    Some(block(
        &tree,
        source,
        MarkdownColors::new(colors, foreground),
        None,
    ))
}

/// The direct transcript supplies an exact current-row action. All other
/// readers and bounded/partial article previews remain passive.
pub(super) fn render_direct(
    source: &str,
    colors: ColorTokens,
    foreground: Hsla,
    action: Option<DirectCodeAction<'_>>,
) -> Div {
    let build = action.map(|(action, pin)| move |range| action.code_button(pin, range));
    let palette = MarkdownColors::new(colors, foreground);
    match parse(source) {
        Some(tree) => block(
            &tree,
            source,
            palette,
            build.as_ref().map(|f| f as CodeButton<'_>),
        ),
        // Rendering budget exceeded or invalid input: retain exact plain text.
        // There is no HTML/browser fallback.
        None => div()
            .text_sm()
            .text_color(palette.foreground)
            .child(source.to_owned()),
    }
}

/// Keep ordinary group body presentation unchanged. Only upgrade a bounded
/// public contribution containing an actual renderable fenced-code card.
pub(super) fn render_group_code(
    source: &str,
    colors: ColorTokens,
    foreground: Hsla,
    button: CodeButton<'_>,
) -> Option<Div> {
    let tree = parse(source)?;
    let mut stack = vec![&tree];
    while let Some(node) = stack.pop() {
        if fenced_range(node, source).is_some() {
            return Some(block(
                &tree,
                source,
                MarkdownColors::new(colors, foreground),
                Some(button),
            ));
        }
        if let Some(children) = node.children() {
            stack.extend(children);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gfm_blocks_and_nested_inline() {
        let tree = parse("# Heading\n\n**Bold _italic_** and `code` ~~strike~~\n\n- [x] task\n\n> quoted\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n```rust\nfn main() {}\n```").unwrap();
        let children = tree.children().unwrap();
        assert!(matches!(children[0], Node::Heading(_)));
        assert!(matches!(children[2], Node::List(_)));
        assert!(matches!(children[3], Node::Blockquote(_)));
        assert!(matches!(children[4], Node::Table(_)));
        assert!(matches!(children[5], Node::Code(_)));
    }

    #[test]
    fn group_passive_structure_is_supported_and_bounded() {
        for source in [
            "# Heading",
            "**Bold**",
            "*emphasis*",
            "~~strike~~",
            "`inline code`",
            "- first\n- second",
            "> quote",
            "| A | B |\n| --- | --- |\n| 1 | 2 |",
            "---",
        ] {
            assert!(has_group_structure(&parse(source).unwrap()), "{source}");
        }
        for source in [
            "Plain text\n\nAnother paragraph",
            "[**label**](https://example.invalid)",
            "![image](https://example.invalid/img.png)",
            "<script>test()</script>",
            "```rust\nfn main() {}\n```",
        ] {
            assert!(!has_group_structure(&parse(source).unwrap()), "{source}");
        }
        assert!(parse(&format!("# {}", "x".repeat(MAX_BYTES))).is_none());
    }

    #[test]
    fn renders_unicode_styles_with_exact_byte_ranges() {
        let source = "**Привет _мир_** `日本語` ~~a~~";
        let tree = parse(source).unwrap();
        let mut inline = Inline::default();
        inline.lower(
            tree.children().unwrap()[0].children().unwrap(),
            HighlightStyle::default(),
            source,
            MarkdownColors::new(ColorTokens::light(), ColorTokens::light().foreground),
        );
        assert_eq!(inline.text, "Привет мир 日本語 a");
        assert_eq!(&inline.text[inline.styles[1].0.clone()], "мир");
        assert_eq!(inline.styles[1].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(inline.styles[1].1.font_style, Some(FontStyle::Italic));
        assert_eq!(&inline.text[inline.mono[0].0.clone()], "日本語");
        assert!(
            inline
                .styles
                .iter()
                .all(|(r, _)| inline.text.is_char_boundary(r.start)
                    && inline.text.is_char_boundary(r.end))
        );
        assert!(inline.styles.windows(2).all(|w| w[0].0.end <= w[1].0.start));
    }

    #[test]
    fn untrusted_markup_destinations_are_literal_and_never_hidden() {
        let source = "Привет [trusted](javascript:alert%281%29) ![image](https://example.invalid/a.png) <script>x</script> <img src=\"file:///etc/passwd\">";
        let tree = parse(source).unwrap();
        let mut inline = Inline::default();
        inline.lower(
            tree.children().unwrap()[0].children().unwrap(),
            HighlightStyle::default(),
            source,
            MarkdownColors::new(ColorTokens::dark(), ColorTokens::dark().foreground),
        );
        assert_eq!(inline.text, source);
        assert!(inline.styles.is_empty());
        assert!(inline.mono.is_empty());
    }

    #[test]
    fn total_transcript_rich_budget_is_bounded() {
        let message = |text: String| {
            conclave::Message::new(
                conclave::Role::Assistant,
                text,
                None,
                conclave::Delivery::Accepted,
            )
            .unwrap()
        };
        let many = (0..100).map(|_| message("x".into())).collect::<Vec<_>>();
        assert_eq!(rich_start(&many), 100 - MAX_RICH_MESSAGES);
        let big = (0..6)
            .map(|_| message("x".repeat(64 * 1024)))
            .collect::<Vec<_>>();
        assert_eq!(rich_start(&big), 2);
        assert_eq!(rich_start(&many[..3]), 0);
    }

    #[test]
    fn shared_rich_budget_never_exceeds_existing_item_or_byte_caps() {
        let mut items = RichBudget::default();
        for _ in 0..MAX_RICH_MESSAGES {
            assert!(items.admit(1));
        }
        assert!(!items.admit(1));
        let mut bytes = RichBudget::default();
        for _ in 0..4 {
            assert!(bytes.admit(MAX_RICH_BYTES_PER_FRAME / 4));
        }
        assert!(!bytes.admit(1));
        assert!(!RichBudget::default().admit(MAX_RICH_BYTES_PER_FRAME + 1));
    }

    #[test]
    fn parser_budget_rejects_overlarge_complex_or_deep_sources() {
        assert!(parse(&"x".repeat(MAX_BYTES + 1)).is_none());
        assert!(parse(&"x\n".repeat(MAX_LINES + 1)).is_none());
        assert!(parse(&"*".repeat(MAX_MARKERS + 1)).is_none());
        assert!(parse(&format!("{}deep", "> ".repeat(MAX_DEPTH + 1))).is_none());
        let table = format!(
            "{}\n{}",
            "| a ".repeat(MAX_COLUMNS + 1),
            "| --- ".repeat(MAX_COLUMNS + 1)
        );
        assert!(parse(&table).is_none());
        assert!(parse("normal plain text").is_some());
    }
}
