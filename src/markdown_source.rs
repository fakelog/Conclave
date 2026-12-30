//! Bounded untrusted Markdown parsing shared by the native renderer and
//! local link-copy candidates. No transport, navigation, file IO or clipboard.
use markdown::{ParseOptions, mdast::Node};
use std::ops::Range;
use url::{Host, Url};

pub const MAX_BYTES: usize = 32 * 1024;
pub const MAX_LINES: usize = 512;
pub const MAX_MARKERS: usize = 512;
pub const MAX_NODES: usize = 512;
pub const MAX_DEPTH: usize = 12;
pub const MAX_COLUMNS: usize = 12;

pub const MAX_WEB_LINKS: usize = 16;
const MAX_URL_BYTES: usize = 2048;

pub fn parse(source: &str) -> Option<Node> {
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

/// A bounded source-positioned destination, never a remote access grant.
/// Only constructed by this parser. No serde/persistence.
#[derive(Clone, PartialEq, Eq)]
pub struct WebLink {
    span: Range<usize>,
    destination: String,
}
impl WebLink {
    /// UTF-8 byte range of the literal destination within the original text.
    pub fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    pub fn destination(&self) -> &str {
        &self.destination
    }
}

/// Conservative subset of plain web links. Query/fragment and encoded
/// destinations remain literal text; they can contain tokens or signatures.
/// A syntactically accepted URL is not a claim that its host/path is trusted,
/// public, currently reachable or free of secret data.
fn plain_web_url(raw: &str) -> bool {
    if raw.len() > MAX_URL_BYTES
        || !(raw.starts_with("https://") || raw.starts_with("http://"))
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":/._~-".contains(&b))
    {
        return false;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return false;
    }
    // No numeric IP, single-label or internationalized/encoded host. This
    // is a presentation restriction, not a DNS or network safety proof.
    let Some(Host::Domain(host)) = parsed.host() else {
        return false;
    };
    if !host.contains('.')
        || host.ends_with('.')
        || host.split('.').any(|part| {
            part.is_empty()
                || part.starts_with("xn--")
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return false;
    }
    // No canonicalization of the user's copied spelling: only permit the
    // parser's ordinary slash added to a host-only URL.
    parsed.as_str() == raw
        || (raw
            .split_once("://")
            .is_some_and(|(_, authority)| !authority.contains('/'))
            && parsed.as_str().strip_suffix('/') == Some(raw))
}

fn unsafe_display_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

fn literal_link(source: &str, link: &markdown::mdast::Link) -> Option<WebLink> {
    if link.title.is_some() || !plain_web_url(&link.url) {
        return None;
    }
    let pos = link.position.as_ref()?;
    let node_span = pos.start.offset..pos.end.offset;
    let literal = source.get(node_span.clone())?;
    // Reject control/format surprises in the entire source node, even if
    // the displayed URL itself is ordinary ASCII.
    if literal.chars().any(unsafe_display_char) {
        return None;
    }
    let url = &link.url;
    let relative_start = if literal == url {
        // A malformed inline Markdown destination can be tokenized as a GFM
        // autolink prefix. Only accept an independent bare link, not one
        // immediately inside a bracket/destination opener or followed by a
        // URL continuation character that the parser omitted.
        let prior = source.get(..node_span.start)?.rsplit('\n').next()?;
        if prior.trim_end_matches([' ', '\t']).ends_with(['[', '('])
            || source
                .get(node_span.end..)?
                .chars()
                .next()
                .is_some_and(|c| {
                    !c.is_whitespace() && !matches!(c, '.' | ',' | ';' | '!' | ')' | ']' | '}')
                })
        {
            return None;
        }
        0
    } else if literal.strip_prefix('<').and_then(|s| s.strip_suffix('>')) == Some(url) {
        1
    } else if literal.starts_with('[') {
        // Use the actual parser's Link node and position, then require that
        // its parsed destination is physically the exact unescaped suffix.
        // No titles, references, whitespace, escape/entity or hidden URL.
        let tail = if literal
            .strip_suffix(')')
            .and_then(|s| s.strip_suffix(url))
            .is_some_and(|s| s.ends_with("]("))
        {
            1
        } else if literal
            .strip_suffix(">)")
            .and_then(|s| s.strip_suffix(url))
            .is_some_and(|s| s.ends_with("](<"))
        {
            2
        } else {
            return None;
        };
        literal.len().checked_sub(tail + url.len())?
    } else {
        return None;
    };
    let start = node_span.start.checked_add(relative_start)?;
    let end = start.checked_add(url.len())?;
    let span = start..end;
    if source.get(span.clone())? != url {
        return None;
    }
    Some(WebLink {
        span,
        destination: url.clone(),
    })
}

/// Up to 16 unambiguous literal destinations in exact source order. A
/// parse/budget failure contributes no candidates, and reference definitions,
/// images, code, HTML, transformed/ambiguous URLs remain source text only.
pub fn web_links(source: &str) -> Vec<WebLink> {
    if source.len() > MAX_BYTES
        || source
            .chars()
            .any(|c| unsafe_display_char(c) && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Vec::new();
    }
    let Some(tree) = parse(source) else {
        return Vec::new();
    };
    // Check every AST descendant first, including nested label children.
    // Extraction below intentionally does not descend into link/reference
    // labels, but that may never hide raw HTML from this independent fence.
    let mut all = vec![&tree];
    while let Some(node) = all.pop() {
        if matches!(node, Node::Html(_)) {
            return Vec::new();
        }
        if let Some(children) = node.children() {
            all.extend(children);
        }
    }
    let mut stack = vec![&tree];
    let mut links = Vec::new();
    while let Some(node) = stack.pop() {
        match node {
            Node::Link(link) => {
                if links.len() < MAX_WEB_LINKS
                    && let Some(candidate) = literal_link(source, link)
                {
                    links.push(candidate);
                }
                // No nested label interpretation.
            }
            Node::LinkReference(_)
            | Node::Image(_)
            | Node::ImageReference(_)
            | Node::Definition(_)
            | Node::Code(_)
            | Node::InlineCode(_) => {}
            _ => {
                if let Some(children) = node.children() {
                    stack.extend(children.iter().rev());
                }
            }
        }
    }
    links
}

/// Resolve only an exact candidate still in the bounded current AST roster.
/// Callers must additionally revalidate the entire owning message and reader
/// action scope; these offsets alone are not a message identity.
pub fn resolve_web_link<'a>(source: &'a str, candidate: &WebLink) -> Option<&'a str> {
    let found = web_links(source)
        .into_iter()
        .find(|current| current == candidate)?;
    source.get(found.span)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_links_exact_utf8_spans_and_source_order() {
        let source = "Начало [обманчивый ярлык](https://example.org/one)\n\n<http://example.net/> and https://example.com/docs.\n\n[angle](<https://example.org/two>) [again](https://example.org/one)";
        let links = web_links(source);
        let destinations: Vec<_> = links.iter().map(WebLink::destination).collect();
        assert_eq!(
            destinations,
            vec![
                "https://example.org/one",
                "http://example.net/",
                "https://example.com/docs",
                "https://example.org/two",
                "https://example.org/one",
            ]
        );
        for candidate in &links {
            assert_eq!(source.get(candidate.span()), Some(candidate.destination()));
            assert_eq!(
                resolve_web_link(source, candidate),
                Some(candidate.destination())
            );
        }
        assert!(
            links
                .windows(2)
                .all(|w| w[0].span().end < w[1].span().start)
        );
        assert_ne!(links[0].span(), links[4].span());
        assert_eq!(
            web_links("https://example.org")[0].destination(),
            "https://example.org"
        );
        assert_eq!(
            web_links("[x](http://example.org:8080/path)")[0].destination(),
            "http://example.org:8080/path"
        );
    }

    #[test]
    fn transformed_or_ambiguous_authorities_and_nonweb_are_literal_only() {
        for raw in [
            "https://name:secret@example.org/path",
            "https://@example.org/path",
            "https://example.org@evil.example/path",
            "https://example.org?sig=literal",
            "https://example.org/#part",
            "https://example.org/%61",
            "https://example.org/a/../b",
            "https://example.org:443/path",
            "https://example.org:0444/path",
            "https://EXAMPLE.org/path",
            "HTTPS://example.org/path",
            "https://example.org./path",
            "https://-example.org/path",
            "https://example-.org/path",
            "https://example..org/path",
            "https://xn--e1afmkfd.example/path",
            "https://пример.example/path",
            "https://127.0.0.1/",
            "https://127.1/",
            "https://2130706433/",
            "https://0x7f.0.0.1/",
            "https://0177.0.0.1/",
            "https://[::1]/",
            "http://localhost/",
            "https:///example.org",
            "https://example.org/a\\b",
            "https://example.org/a\u{202e}b",
            "https://example.org/a\u{7f}b",
            "https://example.org/a b",
            "https://example.org/\tpath",
            "file:///tmp/file",
            "dotfile://fixture",
            "dotatt://fixture",
            "javascript:alert",
            "data:text/plain,example",
        ] {
            assert!(!plain_web_url(raw), "{raw:?}");
            assert!(web_links(&format!("[label]({raw})")).is_empty(), "{raw:?}");
        }
        for source in [
            "[label](https://example.org/path \"title\")",
            "[label]( https://example.org/path)",
            "[label](https://example.org/path )",
            "[label](https://example.org/a&#98;)",
            "[label](https://example.org/a\\.)",
            "[label][key]\n\n[key]: https://example.org/",
            "[https://example.org/path][key]\n\n[key]: https://example.net/",
            "![alt](https://example.org/path)",
            "`https://example.org/path`",
            "```text\nhttps://example.org/path\n```",
            "<a href=\"https://example.org\">https://example.net/</a>",
            "<div>https://example.org</div>",
            "[<span>label</span>](https://example.org/path) and https://example.net/",
            "[<span>label</span>][ref] and https://example.net/\n\n[ref]: https://example.org/path",
            "[label\u{202e}](https://example.org/path)",
            "https://example.org/path\u{200d}",
            "www.example.org/path",
            "[label]( https://example.org/a b)",
            "[label](https://example.org/a b)",
            "https://example.org/path?",
            "https://example.org/path#",
            "[label](relative/path)",
        ] {
            assert!(web_links(source).is_empty(), "{source:?}");
        }
    }

    #[test]
    fn bounded_roster_and_exact_reparse_reject_revised_or_displaced_span() {
        let source = (0..MAX_WEB_LINKS + 4)
            .map(|i| format!("[link{i}](https://example.org/path{i})"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let links = web_links(&source);
        assert_eq!(links.len(), MAX_WEB_LINKS);
        for (i, item) in links.iter().enumerate() {
            assert_eq!(item.destination(), format!("https://example.org/path{i}"));
            assert_eq!(source.get(item.span()), Some(item.destination()));
        }
        let selected = &links[1];
        assert!(resolve_web_link(&source.replace("path1)", "pathX)"), selected).is_none());
        assert!(resolve_web_link(&format!("prefix\n{source}"), selected).is_none());
        assert!(resolve_web_link(&source.replacen("[link1]", "![link1]", 1), selected).is_none());
        let outside = WebLink {
            span: source.rfind("https://example.org/path19").unwrap()..source.len() - 1,
            destination: "https://example.org/path19".into(),
        };
        assert!(resolve_web_link(&source, &outside).is_none());
        assert!(
            web_links(&format!(
                "https://example.org/{}",
                "x".repeat(MAX_URL_BYTES)
            ))
            .is_empty()
        );
        assert!(web_links(&format!("{}\nhttps://example.org/", "x".repeat(MAX_BYTES))).is_empty());
        assert!(
            web_links(&format!(
                "{}\nhttps://example.org/",
                "*".repeat(MAX_MARKERS)
            ))
            .is_empty()
        );
        assert!(
            web_links(&format!(
                "{}\nhttps://example.org/",
                "x\n".repeat(MAX_LINES)
            ))
            .is_empty()
        );
    }
}
