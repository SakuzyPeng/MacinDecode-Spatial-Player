//! A TTML lyric is projected onto the same single primary line and
//! optional secondary text used by the player and both offline exporters.
mod line;
mod timing;

use super::{LyricLine, LyricsDocument, MAX_LINE_BYTES, MAX_LINES};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::HashMap;
use timing::{Children, Clock, Window};

const MAX_DEPTH: usize = 64;

pub(super) fn looks_like(text: &str) -> bool {
    let Some(xml) = text.trim_start().strip_prefix('<') else {
        return false;
    };
    if xml.starts_with("?xml") || xml.starts_with("!--") || xml.starts_with("!DOCTYPE") {
        return true;
    }
    let name = xml
        .split(|c: char| c.is_whitespace() || matches!(c, '/' | '>'))
        .next()
        .unwrap_or("");
    name.rsplit(':').next() == Some("tt")
}

fn error(node: Node<'_, '_>, detail: &str) -> String {
    let pos = node.document().text_pos_at(node.range().start);
    format!("TTML at {pos}: {detail}")
}

// TTML extensions use several namespace URIs and prefixes. Only read
// known local names on the elements where they have defined meanings.
fn attr<'a>(node: Node<'a, '_>, key: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == key)
        .map(|a| a.value())
}

fn secondary(node: Node<'_, '_>) -> bool {
    attr(node, "role").is_some_and(|roles| {
        roles.split_ascii_whitespace().any(|s| {
            matches!(
                s,
                "x-translation" | "x-roman" | "x-romanization" | "x-transliteration" | "x-bg"
            )
        })
    })
}

fn add_secondary(target: &mut String, text: &str) -> Result<(), String> {
    if text.is_empty() || text == target {
        return Ok(());
    }
    let separator = if target.is_empty() { "" } else { "  " };
    if target.len() + separator.len() + text.len() > MAX_LINE_BYTES {
        return Err("TTML: secondary text exceeds line limit".into());
    }
    target.push_str(separator);
    target.push_str(text);
    Ok(())
}

fn translations<'a>(root: Node<'a, '_>) -> Result<HashMap<&'a str, String>, String> {
    let mut result = HashMap::new();
    // Apple lyric metadata can reference the line's key outside the body.
    for item in root
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "text")
    {
        let Some(key) = attr(item, "for") else {
            continue;
        };
        if !item
            .parent_element()
            .is_some_and(|n| matches!(n.tag_name().name(), "translation" | "transliteration"))
        {
            continue;
        }
        let text = item
            .descendants()
            .filter(Node::is_text)
            .filter_map(|n| n.text())
            .collect::<String>();
        let text = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        add_secondary(
            result.entry(key.trim_start_matches('#')).or_default(),
            &text,
        )?;
    }
    Ok(result)
}

struct Reader<'a> {
    clock: Clock,
    translations: HashMap<&'a str, String>,
    lines: Vec<(bool, LyricLine)>,
    timed: bool,
    budget: usize,
}

impl Reader<'_> {
    fn paragraph(
        &mut self,
        node: Node<'_, '_>,
        window: Window,
        inherited: bool,
    ) -> Result<Option<f64>, String> {
        let (mut line, timed, end) = line::read(node, self.clock, window)?;
        if line.text.is_empty() {
            return Ok(end);
        }
        if let Some(key) = attr(node, "key").or_else(|| attr(node, "id"))
            && let Some(text) = self.translations.get(key)
        {
            add_secondary(&mut line.translation, text)?;
        }
        if self.lines.len() >= MAX_LINES || line.text.len() + line.translation.len() > self.budget {
            return Err(error(node, "lyric document exceeds display limits"));
        }
        self.budget -= line.text.len() + line.translation.len();
        self.timed |= timed || inherited;
        self.lines.push((secondary(node), line));
        Ok(end)
    }

    fn section(
        &mut self,
        node: Node<'_, '_>,
        window: Window,
        inherited: bool,
        depth: usize,
    ) -> Result<Option<f64>, String> {
        if depth > MAX_DEPTH {
            return Err(error(node, "too many nested sections"));
        }
        let mut children = Children::new(node, window)?;
        let clock = self.clock.for_children(node, window);
        for child in node.children().filter(Node::is_element) {
            let tag = child.tag_name().name();
            if !matches!(tag, "div" | "p")
                || child.tag_name().namespace() != node.tag_name().namespace()
            {
                continue;
            }
            let time = children.next(child, clock)?;
            let end = if time.empty() {
                time.end
            } else if tag == "p" {
                self.paragraph(child, time, inherited)?
            } else {
                self.section(child, time, inherited || time.timed(), depth + 1)?
            };
            children.advance(end);
        }
        Ok(children.end())
    }
}

pub(super) fn parse(text: &str) -> Result<LyricsDocument, String> {
    let options = ParsingOptions {
        nodes_limit: 250_000,
        allow_dtd: false,
        entity_resolver: None,
    };
    let doc = Document::parse_with_options(text, options).map_err(|e| format!("TTML XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "tt" {
        return Err(error(root, "expected a <tt> root"));
    }
    let body = root
        .children()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == "body"
                && n.tag_name().namespace() == root.tag_name().namespace()
        })
        .ok_or_else(|| error(root, "missing <body>"))?;
    let clock = Clock::new(root)?;
    let window = clock.resolve(body, Window::default(), 0.)?;
    let mut reader = Reader {
        clock,
        translations: translations(root)?,
        lines: vec![],
        timed: false,
        budget: 8 * 1024 * 1024,
    };
    reader.section(body, window, window.anchored, 0)?;
    let doc = if reader.timed {
        LyricsDocument::merge(reader.lines, 0, super::WordEnds::Intervals)
    } else {
        LyricsDocument::from_lines(
            reader.lines.into_iter().map(|(_, line)| line).collect(),
            false,
            0,
        )
    };
    doc.ok_or_else(|| error(body, "no usable lyric lines or line limit exceeded"))
}

#[cfg(test)]
mod tests;
