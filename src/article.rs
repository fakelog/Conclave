//! BotArk MessageBubble.tsx's long-report presentation predicate, not a
//! protocol signal or inferred final answer. Exact UTF-16 thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub units: usize,
    pub collapsible: bool,
}
fn js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{000b}' | '\u{000c}' | '\r' | ' ' | '\u{00a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}
pub fn classify(text: &str) -> Option<Report> {
    let units = text.encode_utf16().count();
    if units <= 360 {
        return None;
    }
    let marker = units > 800
        || text.contains("```")
        || text.split_inclusive('\n').enumerate().any(|(index, line)| {
            let hashes = line.bytes().take_while(|b| *b == b'#').count();
            let heading = (1..=4).contains(&hashes)
                && line[hashes..].chars().next().is_some_and(js_whitespace);
            // Original /\n\|.+\|\n/ requires both boundary newlines and
            // at least one non-line-terminator character between pipes.
            let table = index > 0
                && line.strip_suffix('\n').is_some_and(|row| {
                    row.len() > 2
                        && row.starts_with('|')
                        && row.ends_with('|')
                        && !row[1..row.len() - 1]
                            .chars()
                            .any(|c| matches!(c, '\r' | '\n' | '\u{2028}' | '\u{2029}'))
                });
            heading || table
        });
    marker.then_some(Report {
        units,
        collapsible: units > 720,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn marked(units: usize) -> String {
        format!("# H\n{}", "x".repeat(units - 4))
    }
    #[test]
    fn exact_thresholds_utf16_and_markers() {
        assert!(classify(&marked(360)).is_none());
        assert_eq!(
            classify(&marked(361)),
            Some(Report {
                units: 361,
                collapsible: false
            })
        );
        assert!(!classify(&marked(720)).unwrap().collapsible);
        assert!(classify(&marked(721)).unwrap().collapsible);
        assert!(classify(&"x".repeat(800)).is_none());
        assert!(classify(&"x".repeat(801)).unwrap().collapsible);
        assert!(classify(&"😀".repeat(400)).is_none());
        assert_eq!(classify(&("😀".repeat(400) + "x")).unwrap().units, 801);
        let long = "x".repeat(400);
        assert!(classify(&format!("{long}\n| a |\n")).is_some());
        assert!(classify(&format!("{long}\n| a |")).is_none());
        assert!(classify(&format!("{long}\n # indented")).is_none());
        assert!(classify(&format!("{long}\n##### fifth")).is_none());
        assert!(classify(&format!("{long}\n#### fourth")).is_some());
        assert!(classify(&format!("{long} inline ```")).is_some());
        assert!(classify(&format!("[FINAL] {long}")).is_none());
    }
}
